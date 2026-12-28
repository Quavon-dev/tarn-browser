// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools a shell offers on the page itself, and the lists that name files and sites beside them.

use std::sync::Arc;

use browser_core::prefs::{TAB_CARDS, TabView};
use mobile_core::data::Memory;
use mobile_core::session::Session;
use serde_json::{Value, json};
use shield::ShieldLevel;

fn open() -> (tempfile::TempDir, Session<Memory>) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::open(dir.path(), Arc::new(|| {}));
    call(&mut session, json!({ "do": "setup", "act": "close" }));
    session.all();
    (dir, session)
}

fn call(session: &mut Session<Memory>, call: Value) -> Value {
    session.call(&call.to_string())
}

fn tab(session: &Session<Memory>) -> String {
    let key = session.shell.model.active.unwrap();
    format!("{}{}", if key.private { 'p' } else { 'n' }, key.id)
}

fn event(session: &mut Session<Memory>, view: &str, name: &str, data: Value) -> Value {
    call(session, json!({ "do": "event", "view": view, "name": name, "data": data }))
}

fn load(session: &mut Session<Memory>, url: &str, new: bool) {
    call(session, json!({ "do": "open", "text": url, "new": new }));
    let view = tab(session);
    for name in ["committed", "finished"] {
        event(session, &view, name, json!({ "url": url, "title": "Page", "canGoBack": true, "canGoForward": true }));
    }
}

fn part(session: &mut Session<Memory>, name: &str) -> Value {
    session.all()["parts"][name].clone()
}

fn panel(session: &mut Session<Memory>, id: &str) -> Value {
    call(session, json!({ "do": "panel", "id": id }));
    part(session, "panel")
}

fn command(answer: &Value, name: &str) -> Option<Value> {
    answer["effects"].as_array().unwrap().iter().find(|e| e["name"] == name).map(|e| e["args"].clone())
}

fn shows(answer: &Value, screen: &str) -> bool {
    answer["effects"].as_array().unwrap().contains(&json!({ "do": "show", "screen": screen }))
}

#[test]
fn a_tabs_history_is_read_on_opening_and_goes_with_its_page() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let view = tab(&session);
    assert_eq!(panel(&mut session, "menu")["steps"][0]["held"], json!({ "opens": "pageHistory" }));
    let asked = call(&mut session, json!({ "do": "panel", "id": "pageHistory" }));
    let sides: Vec<_> = asked["effects"].as_array().unwrap().iter().filter(|e| e["name"] == "readHistory").map(|e| e["args"]["back"].clone()).collect();
    assert_eq!(sides, [true, false]);
    assert_eq!(asked["parts"]["panel"]["empty"], Value::Null, "nothing is said before the answers");
    let entries = json!([{ "url": "https://one.test/x", "title": "One" }, { "url": "https://two.test/", "title": "" }]);
    let back = event(&mut session, &view, "historyList", json!({ "back": true, "entries": entries }));
    let section = &back["parts"]["panel"]["sections"][0];
    assert_eq!((&section["title"], &section["rows"][0]["label"], &section["rows"][0]["detail"]), (&json!("Back"), &json!("One"), &json!("one.test")));
    assert_eq!(section["rows"][1]["label"], "two.test");
    let again = event(&mut session, &view, "historyList", json!({ "back": true, "entries": [] }));
    assert_eq!(again["parts"], json!({}), "an answer nobody asked for changes nothing");

    let go = section["rows"][0]["call"].clone();
    let gone = call(&mut session, go.clone());
    assert_eq!(command(&gone, "goToHistory"), Some(json!({ "offset": -1, "url": "https://one.test/x" })));
    assert!(shows(&gone, "page"));
    let mut far = go.clone();
    far["offset"] = json!(-99);
    assert_eq!(command(&call(&mut session, far), "goToHistory"), None);

    let moved = event(&mut session, &view, "committed", json!({ "url": "https://one.test/x", "title": "One" }));
    assert!(shows(&moved, "page"));
    assert_eq!(part(&mut session, "panel"), Value::Null);
    load(&mut session, "https://b.test/", true);
    assert_eq!(command(&call(&mut session, go), "goToHistory"), None, "another tab is in front");
}

#[test]
fn a_tab_without_other_pages_says_so() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let view = tab(&session);
    call(&mut session, json!({ "do": "panel", "id": "pageHistory" }));
    event(&mut session, &view, "historyList", json!({ "back": true, "entries": [] }));
    let last = event(&mut session, &view, "historyList", json!({ "back": false, "entries": [] }));
    assert_eq!(last["parts"]["panel"]["empty"], "No other pages in this tab");
}

#[test]
fn an_area_is_captured_in_the_pages_own_pixels() {
    let (_dir, mut session) = open();
    assert!(!panel(&mut session, "menu")["capture"].to_string().contains("Capture Area"), "there is no page yet");
    load(&mut session, "https://a.test/", false);
    let menu = panel(&mut session, "menu")["capture"].clone();
    assert_eq!((&menu[1]["opens"], &menu[2]["call"]), (&json!("area"), &json!({ "do": "captureElement" })));
    let area = |x: f64, wide: f64| json!({ "do": "captureArea", "width": 400, "height": 800, "x": x, "y": 40, "wide": wide, "high": 100 });
    assert!(panel(&mut session, "area")["hint"].is_string());
    let short = call(&mut session, area(20., 2.));
    assert_eq!(short["effects"], json!([]), "too short a drag leaves the tool open");
    session.shell.step(|s| s.zoom(2.));
    let taken = call(&mut session, area(20., 1000.));
    let args = command(&taken, "screenshot").unwrap();
    assert_eq!([&args["x"], &args["y"], &args["width"], &args["height"]].map(|v| v.as_f64().unwrap()), [10., 20., 190., 50.]);
    assert!(shows(&taken, "page"));
    let nowhere = json!({ "do": "captureArea", "width": 0, "height": 800, "x": 1, "y": 1, "wide": 90, "high": 90 });
    assert_eq!(command(&call(&mut session, nowhere), "screenshot"), None);
}

#[test]
fn an_element_is_never_picked_at_lockdown() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let pick = json!({ "do": "captureElement", "width": 400, "height": 800 });
    assert_eq!(command(&call(&mut session, pick.clone()), "pick").unwrap()["rect"], true);
    assert!(part(&mut session, "page")["picking"].is_object());
    call(&mut session, json!({ "do": "pickCancel" }));
    session.shell.set_site_level(Some(ShieldLevel::Lockdown));
    assert_eq!(command(&call(&mut session, pick), "pick"), None);
    assert_eq!(session.shell.notice.as_deref(), Some(browser_core::capture::NO_PICKER));
}

#[test]
fn the_responsive_size_is_offered_to_developers_and_scales_a_capture() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    assert_eq!(panel(&mut session, "menu")["responsive"], Value::Null);
    session.shell.core.disk.set_setting(devkit::SETTING, "on").unwrap();
    let row = part(&mut session, "panel")["responsive"].clone();
    assert_eq!((&row["value"], &row["on"]), (&json!("Off"), &json!(false)));
    call(&mut session, row["call"].clone());
    assert_eq!(part(&mut session, "panel")["responsive"]["value"], "iPhone SE 375\u{d7}667");
    assert_eq!(part(&mut session, "page")["size"], json!({ "label": "iPhone SE 375\u{d7}667", "width": 375.0, "height": 667.0 }));
    let half = json!({ "do": "captureArea", "width": 187.5, "height": 333.5, "x": 10, "y": 10, "wide": 50, "high": 50 });
    let args = command(&call(&mut session, half), "screenshot").unwrap();
    assert_eq!([&args["x"], &args["width"]].map(|v| v.as_f64().unwrap()), [20., 100.]);
}

#[test]
fn settings_choose_how_the_open_tabs_are_shown() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "size", "width": 400, "height": 800 }));
    assert_eq!(part(&mut session, "tabs")["view"], "cards");
    TAB_CARDS.set(&session.shell.core.disk, false);
    assert_eq!(part(&mut session, "tabs")["view"], "grid");
    for view in TabView::ALL.map(TabView::key) {
        call(&mut session, json!({ "do": "setting", "act": "tabView", "view": view }));
        assert_eq!(part(&mut session, "tabs")["view"], view);
    }
    call(&mut session, json!({ "do": "setting", "act": "tabView", "view": "else" }));
    assert_eq!(part(&mut session, "tabs")["view"], "list");
}

#[test]
fn a_peek_says_when_its_page_is_not_secure() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let view = tab(&session);
    for (url, insecure) in [("https://b.test/", false), ("http://b.test/", true)] {
        event(&mut session, &view, "popup", json!({ "url": url, "peek": true, "link": true }));
        let sheet = part(&mut session, "prompts")["sheet"].clone();
        assert_eq!((&sheet["kind"], &sheet["site"], &sheet["insecure"]), (&json!("peek"), &json!("b.test"), &json!(false)), "{url} is not there yet");
        event(&mut session, "peek", "committed", json!({ "url": url }));
        let sheet = part(&mut session, "prompts")["sheet"].clone();
        assert_eq!((&sheet["insecure"], &sheet["spoken"]), (&json!(insecure), &json!(if insecure { "Not Secure, b.test" } else { "b.test" })), "{url}");
    }
    event(&mut session, "peek", "popup", json!({ "url": "https://c.test/", "peek": true, "link": true }));
    let sheet = part(&mut session, "prompts")["sheet"].clone();
    assert_eq!((&sheet["site"], &sheet["insecure"]), (&json!("b.test"), &json!(true)), "the next page is not there yet, this one is");
    let down = json!({ "url": "http://down.test/", "title": "" });
    event(&mut session, "peek", "started", json!({}));
    event(&mut session, "peek", "failed", json!({ "url": "http://down.test/", "message": "offline" }));
    event(&mut session, "peek", "committed", down.clone());
    assert_eq!(part(&mut session, "prompts")["sheet"]["insecure"], false, "Android's error page in place of the site's");
    event(&mut session, "peek", "started", json!({}));
    event(&mut session, "peek", "committed", down);
    assert_eq!(part(&mut session, "prompts")["sheet"]["insecure"], true, "the same address, loaded after all");
    event(&mut session, "peek", "committed", json!({ "url": "https://b.test/", "title": "Secure again" }));
    assert_eq!(part(&mut session, "prompts")["sheet"]["insecure"], false);
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().set_cert_exception(profile, "b.test", 443, "aa").unwrap();
    session.shell.cert_exceptions();
    assert_eq!(part(&mut session, "prompts")["sheet"]["insecure"], true, "a trusted certificate is still not secure");
}

#[test]
fn a_finished_download_is_named_by_its_file_with_its_site_and_state_beside_it() {
    let (_dir, mut session) = open();
    let profile = session.shell.profile_id().unwrap();
    for (from, path, state) in [("https://a.test/x?id=1", "/tmp/notes.pdf", "finished"), ("film.mp4", "", "failed")] {
        session.shell.core.disk.add_download(profile, from, path, state, 1).unwrap();
    }
    let rows = panel(&mut session, "downloads")["sections"][0]["rows"].clone();
    let mut said: Vec<_> = rows.as_array().unwrap().iter().map(|r| ["label", "detail", "status"].map(|f| r[f].as_str().unwrap().to_owned())).collect();
    said.sort();
    assert_eq!(said, [["film.mp4", "", "Failed"], ["notes.pdf", "a.test", "Saved"]]);
}

#[test]
fn a_pages_source_opens_once_it_answered_and_goes_with_its_page() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let view = tab(&session);
    let more = panel(&mut session, "menu")["more"].as_array().unwrap().clone();
    let row = more.iter().find(|row| row["label"] == "View Page Source").unwrap();
    let asked = call(&mut session, row["call"].clone());
    let answer = json!({ "seq": command(&asked, "readSource").unwrap()["seq"], "url": "https://a.test/", "text": "<p>Hi</p>" });
    assert!(shows(&event(&mut session, &view, "pageSource", answer), "source"));
    let shown = panel(&mut session, "source");
    assert_eq!((&shown["title"], &shown["host"]), (&json!("Page Source"), &json!("a.test")));
    assert_eq!(call(&mut session, json!({ "do": "sourceText" }))["result"], "<p>Hi</p>");
    assert!(shows(&event(&mut session, &view, "committed", json!({ "url": "https://b.test/" })), "page"));
    assert_eq!(call(&mut session, json!({ "do": "sourceText" }))["result"], Value::Null);
}

/// Loads a JSON document in a new tab and waits until it was read.
fn read_json(session: &mut Session<Memory>, url: &str, text: &str) -> String {
    call(session, json!({ "do": "open", "text": url, "new": true }));
    let view = tab(session);
    event(session, &view, "committed", json!({ "url": url }));
    let loaded = event(session, &view, "finished", json!({ "url": url }));
    let seq = command(&loaded, "readJson").unwrap()["seq"].clone();
    event(session, &view, "jsonText", json!({ "seq": seq, "url": url, "text": text }));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while part(session, "json").is_null() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
        call(session, json!({ "do": "wake" }));
    }
    view
}

#[test]
fn each_tabs_json_document_has_a_name_of_its_own() {
    let (_dir, mut session) = open();
    session.shell.set_setting_on("developer_tools", true);
    let first = read_json(&mut session, "https://a.test/a.json", r#"{"a":1}"#);
    let second = read_json(&mut session, "https://b.test/b.json", r#"{"b":1}"#);
    let mut shown = |view: &str| {
        call(&mut session, json!({ "do": "activate", "tab": view }));
        (part(&mut session, "json")["id"].clone(), call(&mut session, json!({ "do": "json" }))["result"].clone())
    };
    let ((a, a_rows), (b, b_rows)) = (shown(&first), shown(&second));
    assert_ne!(a, b, "the shell must not keep one tab's lines for the other");
    assert_eq!([&a_rows["id"], &b_rows["id"]], [&a, &b], "an answer names the document it is of");
    assert_eq!([&a_rows["rows"][1]["label"], &b_rows["rows"][1]["label"]], ["a", "b"]);
}

#[test]
fn a_pages_source_never_stands_under_another_tab() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let view = tab(&session);
    let ask = |session: &mut Session<Memory>| {
        let asked = call(session, json!({ "do": "source" }));
        json!({ "seq": command(&asked, "readSource").unwrap()["seq"], "url": "https://a.test/", "text": "<p>Secret</p>" })
    };
    let late = ask(&mut session);
    load(&mut session, "https://b.test/", true);
    let other = tab(&session);
    assert!(!shows(&event(&mut session, &view, "pageSource", late), "source"), "its tab is not in front any more");
    assert_eq!(call(&mut session, json!({ "do": "sourceText" }))["result"], Value::Null);
    call(&mut session, json!({ "do": "activate", "tab": view }));
    let answer = ask(&mut session);
    assert!(shows(&event(&mut session, &view, "pageSource", answer), "source"));
    panel(&mut session, "source");
    assert!(shows(&call(&mut session, json!({ "do": "activate", "tab": other })), "page"));
    assert_eq!(call(&mut session, json!({ "do": "sourceText" }))["result"], Value::Null);
}

#[test]
fn a_file_the_user_picked_opens_in_a_tab_of_its_own() {
    let (dir, mut session) = open();
    let menu = panel(&mut session, "menu");
    let row = menu["more"].as_array().unwrap().iter().find(|row| row["label"] == "Open File\u{2026}").unwrap().clone();
    assert_eq!((&row["pick"]["kind"], &row["pick"]["types"]), (&json!("file"), &json!(["*/*"])));
    let copy = dir.path().join("picked-1");
    std::fs::write(&copy, "<p>Hi</p>").unwrap();
    let mut chosen = row["call"].clone();
    (chosen["path"], chosen["name"]) = (json!(copy), json!("../page.html"));
    let before = session.shell.model.active;
    assert!(shows(&call(&mut session, chosen.clone()), "page"));
    let url = url::Url::parse(&session.shell.active_url()).unwrap();
    let staged = url.to_file_path().unwrap();
    let opened = url::Url::from_directory_path(session.shell.opened_dir().canonicalize().unwrap()).unwrap().to_file_path().unwrap();
    assert!(session.shell.model.active != before && staged.file_name().unwrap() == "page.html" && staged.starts_with(opened));
    assert_eq!((std::fs::read_to_string(&staged).unwrap().as_str(), copy.exists()), ("<p>Hi</p>", false));
    let open = session.shell.model.active;
    call(&mut session, chosen);
    assert_eq!((session.shell.model.active, part(&mut session, "prompts")["notice"]["text"].as_str().unwrap().contains("could not")), (open, true));
}

#[test]
fn measure_comes_with_the_developer_tools_and_counts_the_pages_own_pixels() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", false);
    let offered = |session: &mut Session<Memory>| panel(session, "menu")["capture"].as_array().unwrap().iter().any(|row| row["opens"] == "measure");
    assert!(!offered(&mut session));
    session.shell.set_setting_on("developer_tools", true);
    assert!(offered(&mut session));
    assert_eq!(panel(&mut session, "measure")["id"], "measure");
    call(&mut session, json!({ "do": "zoom", "step": 1.0 }));
    let measure = |session: &mut Session<Memory>, x: f64, wide: f64| {
        call(session, json!({ "do": "measure", "width": 400, "height": 800, "x": x, "y": 40, "wide": wide, "high": wide }))["result"].clone()
    };
    let shown = measure(&mut session, 20., 100.);
    assert_eq!((&shown["label"], &shown["click"]), (&json!("50 \u{d7} 50 px  at 10, 20"), &json!(false)));
    assert_eq!(
        (&shown["across"][10], shown["across"].as_array().unwrap().len(), shown["down"].as_array().unwrap().len()),
        (&json!({ "at": 200.0, "label": "100" }), 21, 41)
    );
    assert_eq!(measure(&mut session, 20., 1.)["click"], true);
    let view = tab(&session);
    assert!(shows(&event(&mut session, &view, "committed", json!({ "url": "https://b.test/" })), "page"), "it closes with its page");
}

#[test]
fn a_json_page_lists_its_nodes_while_the_developer_tools_are_on() {
    let (_dir, mut session) = open();
    session.shell.set_setting_on("developer_tools", true);
    let view = read_json(&mut session, "https://a.test/data.json", r#"{"a":[1,2]}"#);
    let first = part(&mut session, "json");
    let labels = |answer: &Value| answer["result"]["rows"].as_array().unwrap().iter().map(|row| row["label"].clone()).collect::<Vec<_>>();
    assert_eq!(labels(&call(&mut session, json!({ "do": "json" }))), ["", "a"]);
    assert_eq!(labels(&call(&mut session, json!({ "do": "json", "path": [0] }))), ["", "a", "0", "1"]);
    assert_ne!(part(&mut session, "json")["id"], first["id"], "the shell reads the lines again");
    assert!(call(&mut session, json!({ "do": "json", "raw": true }))["result"]["text"].as_str().unwrap().contains("\"a\""));
    event(&mut session, &view, "committed", json!({ "url": "https://b.test/" }));
    assert!(part(&mut session, "json").is_null());
}
