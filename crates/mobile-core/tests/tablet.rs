// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::layout::Layout;
use browser_core::theme::ThemeRef;
use mobile_core::data::Memory;
use mobile_core::session::Session;
use mobile_core::shell::Shell;
use serde_json::{Value, json};

fn call(session: &mut Session<Memory>, call: Value) -> Value {
    session.call(&call.to_string())
}

fn open() -> (tempfile::TempDir, Session<Memory>) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::open(dir.path(), Arc::new(|| {}));
    call(&mut session, json!({ "do": "setup", "act": "close" }));
    call(&mut session, json!({ "do": "size", "width": 1280, "height": 800 }));
    (dir, session)
}

fn part(session: &mut Session<Memory>, name: &str) -> Value {
    session.all()["parts"][name].clone()
}

fn load(session: &mut Session<Memory>, url: &str, title: &str) -> String {
    call(session, json!({ "do": "open", "text": url, "new": true }));
    let tab = part(session, "tabs")["active"].as_str().unwrap().to_owned();
    for name in ["committed", "finished"] {
        call(session, json!({ "do": "event", "view": tab, "name": name, "data": { "url": url, "title": title } }));
    }
    tab
}

fn titles(suggestions: &Value) -> Vec<(String, Vec<String>)> {
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let sections = suggestions["sections"].as_array().unwrap().iter();
    sections.map(|s| (text(&s["title"]), s["rows"].as_array().unwrap().iter().map(|r| text(&r["label"])).collect())).collect()
}

#[test]
fn only_a_window_with_room_for_the_sidebar_gets_its_parts() {
    let (_dir, mut session) = open();
    let tablet = json!({
        "shown": true, "sidebar": true, "address": "sidebar", "tabs": "side", "hint": "Search, enter address, or type > for commands",
        "strip": null, "split": null, "switcher": null, "peeking": false, "card": null,
        "style": { "tiles": "square", "cards": true, "dots": true, "dim": false, "autoHide": false, "slim": true, "frame": null },
    });
    assert_eq!(part(&mut session, "tablet"), tablet);
    let narrow = call(&mut session, json!({ "do": "size", "width": 500, "height": 800 }));
    assert_eq!((&narrow["parts"]["tablet"], narrow["parts"].get("sidebar")), (&json!({ "shown": false }), None));
    let parts = session.all()["parts"].clone();
    assert_eq!((parts.get("tablet"), parts.get("sidebar")), (None, None), "a phone never hears of it");
    let turned = call(&mut session, json!({ "do": "size", "width": 800, "height": 1280 }));
    assert_eq!(turned["parts"]["tablet"], tablet);
}

#[test]
fn the_sidebar_lists_pins_folders_and_loose_tabs_as_they_are_dropped() {
    let (_dir, mut session) = open();
    let (a, b, c) =
        (load(&mut session, "https://a.test/", "Alpha"), load(&mut session, "https://b.test/", "Beta"), load(&mut session, "https://c.test/", "Gamma"));
    call(&mut session, json!({ "do": "sidebarCommand", "on": "space", "act": "newFolder" }));
    let folder = part(&mut session, "sidebar")["pinned"][0]["id"].clone();
    call(&mut session, json!({ "do": "drop", "tab": a, "kind": "tile" }));
    call(&mut session, json!({ "do": "drop", "tab": b, "kind": "pinned", "folder": folder }));
    let bar = part(&mut session, "sidebar");
    assert_eq!(bar["tiles"], json!([a]));
    let shut = json!({ "kind": "folder", "id": folder, "name": "Folder 1", "icon": "", "open": false, "depth": 0, "holds": { "sites": ["letter:B:#e6b800ff:#0f1b28ff"], "count": 1 } });
    let mut opened = shut.clone();
    (opened["open"], opened["holds"]) = (json!(true), Value::Null);
    assert_eq!(bar["pinned"], json!([opened, { "kind": "tab", "tabs": [b], "depth": 1 }]));
    assert!(bar["loose"].as_array().unwrap().contains(&json!({ "kind": "tab", "tabs": [c], "depth": 0 })));
    call(&mut session, json!({ "do": "group", "id": folder, "folder": true, "collapsed": true }));
    assert_eq!(part(&mut session, "sidebar")["pinned"], json!([shut]));
    let asked = call(&mut session, json!({ "do": "sidebarCommand", "on": "folder", "id": folder, "act": "deleteFolder" }));
    assert_eq!(asked["result"]["confirm"]["title"], "Delete this folder?");
    call(&mut session, json!({ "do": "sidebarCommand", "on": "folder", "id": folder, "act": "deleteFolder", "confirmed": true }));
    assert_eq!(part(&mut session, "sidebar")["pinned"], json!([]));
}

#[test]
fn the_sidebar_and_the_tabs_on_top_can_be_switched() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "sidebar" }));
    let shown = part(&mut session, "tablet");
    assert_eq!((&shown["sidebar"], &shown["address"]), (&json!(false), &json!("top")));
    call(&mut session, json!({ "do": "sidebar" }));
    call(&mut session, json!({ "do": "tabsOnTop" }));
    let shown = part(&mut session, "tablet");
    assert_eq!((&shown["sidebar"], &shown["tabs"]), (&json!(false), &json!("top")));
}

#[test]
fn the_command_card_switches_to_the_tabs_that_match_and_runs_commands() {
    let (_dir, mut session) = open();
    let a = load(&mut session, "https://alpha.test/", "Alpha");
    load(&mut session, "https://beta.test/", "Beta");
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "alp" }));
    let found = part(&mut session, "suggestions");
    assert_eq!(titles(&found)[0], ("Switch to".into(), vec!["Alpha".into()]));
    let row = &found["sections"][0]["rows"][0];
    assert_eq!((&row["detail"], &row["does"]), (&json!("alpha.test"), &json!("Switch to Tab")));
    call(&mut session, json!({ "do": "pick", "id": row["id"] }));
    assert_eq!(part(&mut session, "tabs")["active"], json!(a));
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": ">show history" }));
    let listed = part(&mut session, "suggestions");
    assert_eq!((titles(&listed), &listed["go"]), (vec![("Commands".into(), vec!["Show History".into()])], &Value::Null));
    assert_eq!(call(&mut session, json!({ "do": "go" }))["effects"], json!([{ "do": "show", "screen": "history" }]));
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": ">change theme" }));
    assert_eq!(call(&mut session, json!({ "do": "go" }))["effects"], json!([{ "do": "show", "screen": "settings:appearance" }]));
}

#[test]
fn a_command_nobody_knows_is_neither_searched_for_nor_opened() {
    let (_dir, mut session) = open();
    load(&mut session, "https://alpha.test/", "Alpha");
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "> no such command" }));
    let shown = part(&mut session, "suggestions");
    assert_eq!(call(&mut session, json!({ "do": "go" }))["effects"], json!([]));
    assert_eq!((part(&mut session, "suggestions"), session.shell.active_url()), (shown, "https://alpha.test/".to_owned()), "the card stays");
}

#[test]
fn the_command_card_clips_the_page_at_its_size_to_an_easel_but_never_a_new_tab_or_a_private_page() {
    let (_dir, mut session) = open();
    let listed = |session: &mut Session<Memory>| {
        call(session, json!({ "do": "field" }));
        call(session, json!({ "do": "type", "text": ">clip to" }));
        titles(&part(session, "suggestions")).into_iter().flat_map(|(_, rows)| rows).any(|row| row == "Clip to Easel")
    };
    load(&mut session, "https://alpha.test/", "Alpha");
    assert!(listed(&mut session));
    let done = call(&mut session, json!({ "do": "go", "width": 900., "height": 700. }));
    let rect = done["effects"].as_array().unwrap().iter().find(|e| e["name"] == "snapshotRect").unwrap()["args"].clone();
    assert_eq!((&rect["width"], &rect["height"]), (&json!(900.), &json!(700.)));
    call(&mut session, json!({ "do": "newTab" }));
    assert!(!listed(&mut session));
    call(&mut session, json!({ "do": "cancel" }));
    call(&mut session, json!({ "do": "private", "on": true }));
    load(&mut session, "https://beta.test/", "Beta");
    assert!(!listed(&mut session));
}

#[test]
fn a_new_tab_shows_the_start_page_without_the_card() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "newTab" }));
    let parts = session.all()["parts"].clone();
    assert_eq!((&parts["start"]["shown"], &parts["suggestions"]["open"]), (&json!(true), &json!(false)));
    let bar = &parts["sidebar"];
    assert_eq!(bar["fresh"], json!(true));
    assert!(!bar["loose"].to_string().contains(&format!("{}", parts["tabs"]["active"])), "the row New Tab stands for the new tab: {}", bar["loose"]);
}

fn window(session: &mut Session<Memory>) -> Value {
    part(session, "tablet")
}

fn two_beside(session: &mut Session<Memory>) -> (String, String) {
    let (a, b) = (load(session, "https://a.test/", "Alpha"), load(session, "https://b.test/", "Beta"));
    call(session, json!({ "do": "split", "act": "drop", "tab": a, "x": 0.2, "y": 0.5 }));
    (a, b)
}

#[test]
fn a_tab_dropped_on_a_side_of_the_page_splits_the_window_there() {
    let (_dir, mut session) = open();
    let (a, b) = (load(&mut session, "https://a.test/", "Alpha"), load(&mut session, "http://b.test/", "Beta"));
    let over = |x: f64, tab: &str| json!({ "do": "split", "act": "over", "tab": tab, "x": x, "y": 0.5 });
    assert_eq!(call(&mut session, over(0.2, &a))["result"], json!({ "label": "Split on the left", "place": [0.0, 0.0, 0.5, 1.0] }));
    assert_eq!(call(&mut session, over(0.8, &a))["result"], json!({ "label": "Split on the right", "place": [0.5, 0.0, 0.5, 1.0] }));
    assert!(call(&mut session, over(0.8, &b))["result"].is_null(), "not beside itself");
    assert!(window(&mut session)["split"].is_null(), "looking changes nothing");
    call(&mut session, json!({ "do": "split", "act": "drop", "tab": a, "x": 0.2, "y": 0.5 }));
    let split = window(&mut session)["split"].clone();
    let pane = |ix: usize| split["panes"][ix].clone();
    assert_eq!((&pane(0)["tab"], &pane(0)["front"], &pane(0)["place"]), (&json!(a), &json!(true), &json!([0.0, 0.0, 0.5, 1.0])));
    assert_eq!((&pane(1)["host"], &pane(1)["warning"], &pane(1)["secure"]), (&json!("b.test"), &json!("Not Secure"), &json!(false)));
    assert_eq!(pane(1)["label"], "Address: Not Secure, b.test");
    assert_eq!(split["dividers"], json!([{ "divider": "column", "line": [0.5, 0.0, 0.0, 1.0] }]));
    assert_eq!(call(&mut session, over(0.8, &a))["result"]["label"], "Swap");
    call(&mut session, json!({ "do": "split", "act": "drop", "tab": a, "x": 0.8, "y": 0.5 }));
    assert_eq!(window(&mut session)["split"]["panes"][0]["tab"], json!(b));
}

#[test]
fn a_pane_without_a_page_is_called_new_tab() {
    let (_dir, mut session) = open();
    let a = load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "newTab" }));
    call(&mut session, json!({ "do": "split", "act": "drop", "tab": a, "x": 0.2, "y": 0.5 }));
    let panes = window(&mut session)["split"]["panes"].clone();
    assert_eq!((&panes[0]["label"], &panes[1]["host"], &panes[1]["label"]), (&json!("Address: a.test"), &json!(""), &json!("New Tab")));
}

#[test]
fn a_phone_on_its_side_names_both_pages_of_a_split() {
    let (_dir, mut session) = open();
    let a = two_beside(&mut session).0;
    assert!(part(&mut session, "page")["split"].is_null(), "a tablet has it in its own part");
    call(&mut session, json!({ "do": "size", "width": 844, "height": 390 }));
    let parts = session.all()["parts"].clone();
    let panes = &parts["page"]["split"]["panes"];
    assert_eq!((&panes[0]["tab"], &panes[0]["front"], &panes[0]["host"], &panes[0]["secure"]), (&json!(a), &json!(true), &json!("a.test"), &json!(true)));
    assert_eq!((&panes[1]["front"], &panes[1]["host"], &panes[1]["place"]), (&json!(false), &json!("b.test"), &json!([0.5, 0.0, 0.5, 1.0])));
    call(&mut session, json!({ "do": "size", "width": 390, "height": 844 }));
    assert!(part(&mut session, "page")["split"].is_null(), "upright only one of them shows");
}

#[test]
fn panes_resize_take_the_focus_and_end_with_the_window_s_room() {
    let (_dir, mut session) = open();
    let (a, b) = two_beside(&mut session);
    call(&mut session, json!({ "do": "split", "act": "resize", "divider": "column", "share": 0.25 }));
    assert_eq!(window(&mut session)["split"]["dividers"][0]["line"], json!([0.25, 0.0, 0.0, 1.0]));
    call(&mut session, json!({ "do": "event", "view": b, "name": "pressed", "data": {} }));
    let front = |session: &mut Session<Memory>| part(session, "tabs")["active"].clone();
    assert_eq!(front(&mut session), json!(b), "a press in a pane brings it to the front");
    call(&mut session, json!({ "do": "split", "act": "even" }));
    assert_eq!(window(&mut session)["split"]["panes"][0]["place"], json!([0.0, 0.0, 0.5, 1.0]));
    let menu = call(&mut session, json!({ "do": "tabMenu", "tab": b }))["result"].clone();
    let split = menu.as_array().unwrap().iter().find(|row| row["label"] == "Split View").expect("the menu offers it").clone();
    let id = |label: &str| split["items"].as_array().unwrap().iter().find(|row| row["label"] == label).unwrap()["id"].clone();
    call(&mut session, json!({ "do": "tabCommand", "tab": b, "id": id("Rotate Layout") }));
    assert_eq!(window(&mut session)["split"]["dividers"][0]["divider"], "row");
    call(&mut session, json!({ "do": "size", "width": 400, "height": 800 }));
    let views = session.all()["parts"]["views"].clone();
    let shown = views.as_array().unwrap().iter().filter(|v| v["props"].as_array().unwrap().contains(&json!(["shown", true])));
    assert_eq!(shown.map(|v| v["view"].clone()).collect::<Vec<_>>(), [json!(b)], "a narrow window shows one page");
    call(&mut session, json!({ "do": "size", "width": 1280, "height": 800 }));
    call(&mut session, json!({ "do": "tabCommand", "tab": b, "id": id("Close Split View") }));
    assert!(window(&mut session)["split"].is_null() && part(&mut session, "tabs")["tabs"].as_array().unwrap().iter().any(|t| t["id"] == json!(a)));
}

#[test]
fn a_phone_on_its_side_can_leave_a_split() {
    let (_dir, mut session) = open();
    let (a, _) = two_beside(&mut session);
    let offered = |session: &mut Session<Memory>| {
        call(session, json!({ "do": "panel", "id": "menu" }));
        let acts = part(session, "panel")["acts"].clone();
        let close = acts.as_array().unwrap().iter().find(|act| act["label"] == "Close Split View").map(|act| act["call"].clone());
        let menu = call(session, json!({ "do": "tabMenu", "tab": a }))["result"].clone();
        (close, menu.as_array().unwrap().iter().any(|row| row["label"] == "Split View"))
    };
    call(&mut session, json!({ "do": "size", "width": 915, "height": 412 }));
    let (close, listed) = offered(&mut session);
    assert!(listed, "a held tab offers it too");
    call(&mut session, close.expect("the page menu offers it"));
    assert_eq!(offered(&mut session), (None, true));
    call(&mut session, json!({ "do": "size", "width": 412, "height": 915 }));
    assert_eq!(offered(&mut session), (None, false), "upright there is room for one page");
}

#[test]
fn a_pane_leaves_its_split_or_closes_with_its_tab() {
    let (_dir, mut session) = open();
    let (a, b) = two_beside(&mut session);
    let act = |session: &mut Session<Memory>, tab: &str, label: &str| {
        let panes = window(session)["split"]["panes"].clone();
        let pane = panes.as_array().unwrap().iter().find(|pane| pane["tab"] == json!(tab)).unwrap().clone();
        let act = pane["acts"].as_array().unwrap().iter().find(|act| act["label"] == label).unwrap().clone();
        call(session, act["call"].clone());
    };
    let open = |session: &mut Session<Memory>, tab: &str| part(session, "tabs")["tabs"].as_array().unwrap().iter().any(|t| t["id"] == json!(tab));
    act(&mut session, &a, "Remove from Split View");
    assert!(window(&mut session)["split"].is_null() && open(&mut session, &a) && open(&mut session, &b));
    let (c, d) = two_beside(&mut session);
    act(&mut session, &c, "Close Tab");
    assert!(window(&mut session)["split"].is_null() && !open(&mut session, &c) && open(&mut session, &d));
}

#[test]
fn a_pane_that_shows_no_page_says_why() {
    let (_dir, mut session) = open();
    let (a, b) = two_beside(&mut session);
    call(&mut session, json!({ "do": "activate", "tab": b }));
    call(
        &mut session,
        json!({ "do": "event", "view": a, "name": "blocked", "data": { "url": "https://bad.test/", "reason": "listed", "category": "malware" } }),
    );
    let split = window(&mut session)["split"].clone();
    assert_eq!(split["panes"][0]["note"], "Tarn stopped this page");
    let view = session.all()["parts"]["views"].as_array().unwrap().iter().find(|v| v["view"] == json!(a)).unwrap().clone();
    assert!(view["props"].as_array().unwrap().contains(&json!(["shown", false])), "what it showed before does not stay in view");
}

#[test]
fn a_split_comes_back_after_a_restart_unless_it_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let start = || Session::<Memory>::open(dir.path(), Arc::new(|| {}));
    let mut session = start();
    let split = |session: &mut Session<Memory>| {
        let keys: Vec<_> = ["https://a.test/", "https://b.test/"].iter().map(|url| session.shell.new_tab(Some(url)).unwrap()).collect();
        assert!(session.shell.splits.join(keys[0], keys[1]) && session.shell.splits.rotate(keys[0]));
        keys
    };
    let keys = split(&mut session);
    session.shell.enter_private();
    let hidden = split(&mut session);
    assert!(hidden[0].private);
    for _ in 0..2 {
        call(&mut session, json!({ "do": "tick", "on": true }));
    }
    let shares = session.shell.splits.of(keys[0]).unwrap().shares();
    drop(session);
    let mut session = start();
    assert_eq!(session.shell.splits.of(keys[1]).unwrap().shares(), shares);
    assert_eq!(session.shell.core.disk.setting("tab_splits").unwrap().unwrap().matches("panes").count(), 1);
    session.shell.close_many(&keys[..1]);
    for _ in 0..2 {
        call(&mut session, json!({ "do": "tick", "on": true }));
    }
    drop(session);
    assert!(!start().shell.splits.contains(keys[1]));
}

#[test]
fn a_pane_whose_load_failed_is_covered_while_it_is_named_whichever_pane_is_in_front() {
    for error_page in [false, true] {
        let (_dir, mut session) = open();
        let (a, b) = two_beside(&mut session);
        call(&mut session, json!({ "do": "activate", "tab": b }));
        let pane = |session: &mut Session<Memory>| {
            let all = session.all()["parts"].clone();
            let (panes, views) = (all["tablet"]["split"]["panes"].as_array().unwrap(), all["views"].as_array().unwrap());
            let props = views.iter().find(|v| v["view"] == json!(a)).unwrap()["props"].as_array().unwrap();
            let pane = panes.iter().find(|p| p["tab"] == json!(a)).unwrap();
            (pane["host"].clone(), pane["note"].clone(), props.iter().find(|p| p[0] == "shown").unwrap()[1].clone())
        };
        let before = pane(&mut session);
        assert_eq!((&before.1, &before.2), (&json!(null), &json!(true)));
        call(
            &mut session,
            json!({ "do": "event", "view": a, "name": "failed", "data": { "url": "https://down.test/", "message": "offline", "errorPage": error_page } }),
        );
        let failed = (json!("down.test"), json!("This page could not be loaded"), json!(false));
        assert_eq!(pane(&mut session), failed);
        call(&mut session, json!({ "do": "activate", "tab": a }));
        call(&mut session, json!({ "do": "activate", "tab": b }));
        assert_eq!(pane(&mut session), failed, "and stays so when it had the focus");
    }
}

#[test]
fn tabs_on_top_come_in_a_row_with_a_split_as_one() {
    let (_dir, mut session) = open();
    let c = load(&mut session, "https://c.test/", "Gamma");
    call(&mut session, json!({ "do": "drop", "tab": c, "kind": "pinned" }));
    let (a, b) = two_beside(&mut session);
    assert!(window(&mut session)["strip"].is_null());
    call(&mut session, json!({ "do": "key", "keys": "ctrl+alt+shift+t" }));
    let shown = window(&mut session);
    assert_eq!((&shown["tabs"], &shown["sidebar"], &shown["strip"]["pinned"]), (&json!("top"), &json!(false), &json!([c])));
    assert!(shown["strip"]["tabs"].as_array().unwrap().contains(&json!([a, b])));
}

#[test]
fn ctrl_tab_steps_through_the_recent_tabs_until_ctrl_is_let_go() {
    let (_dir, mut session) = open();
    let (a, b) = (load(&mut session, "https://a.test/", "Alpha"), load(&mut session, "https://b.test/", "Beta"));
    let press = |session: &mut Session<Memory>, keys: &str| call(session, json!({ "do": "key", "keys": keys }));
    let first = press(&mut session, "ctrl+tab");
    assert_eq!(first["result"], "held");
    assert!(window(&mut session)["switcher"].is_null(), "a quick press shows no list");
    call(&mut session, first["effects"][0]["call"].clone());
    let open = window(&mut session)["switcher"].clone();
    assert_eq!((&open["tabs"][0], &open["at"]), (&json!(b), &json!(1)));
    assert_eq!(open["hint"], "Tab to move · Let go to switch · Esc to stay");
    call(&mut session, json!({ "do": "switch" }));
    assert_eq!((part(&mut session, "tabs")["active"].clone(), window(&mut session)["switcher"].is_null()), (open["tabs"][1].clone(), true));
    press(&mut session, "ctrl+tab");
    assert_eq!(press(&mut session, "escape")["result"], true);
    call(&mut session, json!({ "do": "switch" }));
    assert_eq!(part(&mut session, "tabs")["active"], open["tabs"][1], "Esc stays");
    assert_eq!(press(&mut session, "ctrl+c")["result"], Value::Null, "the page's own key");
    assert_eq!(press(&mut session, "escape")["result"], false);
    press(&mut session, "ctrl+l");
    assert_eq!(press(&mut session, "escape")["result"], "back");
    let _ = a;
}

#[test]
fn the_shortcuts_are_listed_and_run_from_the_card_too() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let list = call(&mut session, json!({ "do": "shortcuts" }))["result"].clone();
    assert_eq!(list["title"], "Keyboard shortcuts");
    assert_eq!(list["sections"][0]["rows"][0], json!({ "label": "New tab", "keys": "Ctrl+T" }));
    let taken = list["pressed"].as_array().unwrap();
    assert!([("ctrl+t", "New tab"), ("ctrl+1", "Select tab 1")].iter().all(|(keys, label)| taken.contains(&json!({ "keys": keys, "label": label }))));
    call(&mut session, json!({ "do": "field", "new": false }));
    let found = call(&mut session, json!({ "do": "type", "text": ">tabs on top" }))["parts"]["suggestions"].clone();
    assert_eq!(titles(&found)[0].1[0], "Tabs on Top");
    call(&mut session, json!({ "do": "go" }));
    assert_eq!(window(&mut session)["tabs"], "top");
}

#[test]
fn undo_reopens_a_closed_tab_but_leaves_typing_alone() {
    let (_dir, mut session) = open();
    let tab = call(&mut session, json!({ "do": "open", "text": "https://a.test/", "new": true }))["parts"]["tabs"]["active"].clone();
    let count = session.shell.tab_count();
    call(&mut session, json!({ "do": "close", "tab": tab }));
    assert_eq!(session.shell.tab_count(), count - 1);
    let typing = call(&mut session, json!({ "do": "key", "keys": "ctrl+z", "typing": true }));
    assert_eq!((&typing["result"], session.shell.tab_count()), (&Value::Null, count - 1));
    assert_eq!(call(&mut session, json!({ "do": "key", "keys": "ctrl+z" }))["result"], true);
    assert_eq!(session.shell.tab_count(), count);
    assert_eq!(call(&mut session, json!({ "do": "key", "keys": "ctrl+z" }))["result"], false, "nothing is left to take back");
}

fn list(session: &mut Session<Memory>, title: &str) -> Value {
    let lists = part(session, "sidebar")["lists"].clone();
    lists.as_array().unwrap().iter().find(|list| list["title"] == title).cloned().unwrap_or_default()
}

fn names(list: &Value) -> Vec<(String, u64)> {
    list["rows"].as_array().unwrap().iter().map(|row| (row["title"].as_str().unwrap().to_owned(), row["depth"].as_u64().unwrap())).collect()
}

fn menu(session: &mut Session<Memory>, on: &str, id: &Value) -> Vec<String> {
    let rows = call(session, json!({ "do": "sidebarMenu", "on": on, "id": id }))["result"].clone();
    rows.as_array().unwrap().iter().map(|row| row["label"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn bookmarks_unfold_in_the_sidebar_move_by_menu_and_drag_and_open_their_page() {
    let (_dir, mut session) = open();
    assert_eq!(list(&mut session, "Bookmarks"), Value::Null, "nothing to list yet");
    for (url, title) in [("https://a.test/", "Alpha"), ("https://b.test/", "Beta")] {
        load(&mut session, url, title);
        call(&mut session, json!({ "do": "bookmark" }));
    }
    let shut = list(&mut session, "Bookmarks");
    assert_eq!((&shut["open"], &shut["rows"]), (&json!(false), &json!([])));
    call(&mut session, shut["fold"].clone());
    let shown = list(&mut session, "Bookmarks");
    assert_eq!(names(&shown), [("Alpha".into(), 0), ("Beta".into(), 0)]);
    let (a, b) = (shown["rows"][0]["mark"].clone(), shown["rows"][1]["mark"].clone());
    assert_eq!(menu(&mut session, "mark", &a), ["Move Down", "Manage Bookmarks"]);
    call(&mut session, json!({ "do": "sidebarCommand", "on": "mark", "act": "down", "id": a }));
    assert_eq!(names(&list(&mut session, "Bookmarks")), [("Beta".into(), 0), ("Alpha".into(), 0)]);
    let over = |act: &str, share: f32| json!({ "do": "sidebarCommand", "on": "mark", "act": act, "id": a, "target": b, "share": share });
    assert_eq!(call(&mut session, over("over", 0.1))["result"], "before");
    assert_eq!(call(&mut session, over("over", 0.9))["result"], "after");
    call(&mut session, over("drop", 0.1));
    assert_eq!(names(&list(&mut session, "Bookmarks")), [("Alpha".into(), 0), ("Beta".into(), 0)]);
    let onto_itself = json!({ "do": "sidebarCommand", "on": "mark", "act": "over", "id": a, "target": a, "share": 0.5 });
    assert_eq!(call(&mut session, onto_itself)["result"], Value::Null);
    call(&mut session, json!({ "do": "sidebarCommand", "on": "marks", "act": "hide" }));
    assert_eq!(list(&mut session, "Bookmarks"), Value::Null);
}

#[test]
fn a_bookmark_in_the_sidebar_shows_the_tab_that_has_it_and_a_folder_unfolds() {
    let (_dir, mut session) = open();
    let a = load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "bookmark" }));
    load(&mut session, "https://b.test/", "Beta");
    call(&mut session, json!({ "do": "panel", "id": "bookmarks" }));
    call(&mut session, json!({ "do": "panelAct", "act": "newFolder" }));
    let marks = list(&mut session, "Bookmarks");
    call(&mut session, marks["fold"].clone());
    let rows = list(&mut session, "Bookmarks")["rows"].clone();
    let folder = rows.as_array().unwrap().iter().find(|row| row["open"] == false).unwrap().clone();
    let page = rows.as_array().unwrap().iter().find(|row| row["title"] == "Alpha").unwrap().clone();
    let into = json!({ "do": "sidebarCommand", "on": "mark", "act": "drop", "id": page["mark"], "target": folder["mark"], "share": 0.5 });
    call(&mut session, into);
    call(&mut session, folder["call"].clone());
    let depths: Vec<u64> = names(&list(&mut session, "Bookmarks")).into_iter().map(|(_, depth)| depth).collect();
    assert_eq!(depths, [0, 1]);
    call(&mut session, page["call"].clone());
    assert_eq!(part(&mut session, "tabs")["active"], json!(a));
}

#[test]
fn a_folder_is_made_live_from_an_address_refreshed_by_its_page_and_stopped() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "sidebarCommand", "on": "space", "act": "newFolder" }));
    let id = part(&mut session, "sidebar")["pinned"][0]["id"].clone();
    let act = |act: &str| json!({ "do": "sidebarCommand", "on": "folder", "id": id, "act": act });
    assert_eq!(
        menu(&mut session, "folder", &id),
        ["Rename\u{2026}", "Change Icon\u{2026}", "New Subfolder", "Make Live Folder\u{2026}", "Delete Folder\u{2026}"]
    );
    assert_eq!(call(&mut session, act("makeLive"))["result"]["source"], browser_core::live_folder::PROMPT);
    let made = |source: &str| json!({ "do": "sidebarCommand", "on": "folder", "id": id, "act": "makeLive", "source": source });
    assert_eq!(call(&mut session, made("javascript:alert(1)"))["result"], browser_core::live_folder::REFUSED);
    assert_eq!(call(&mut session, made("https://a.test/feed.xml"))["result"], Value::Null);
    let live = ["Rename\u{2026}", "Change Icon\u{2026}", "New Subfolder", "Open Source to Refresh", "Stop Updating", "Delete Folder\u{2026}"];
    assert_eq!(menu(&mut session, "folder", &id), live);
    call(&mut session, act("openSource"));
    assert_eq!(session.shell.active_url(), "https://a.test/feed.xml");
    call(&mut session, act("stopLive"));
    assert!(menu(&mut session, "folder", &id).contains(&"Make Live Folder\u{2026}".to_owned()));
}

#[test]
fn the_icon_of_a_folder_or_group_is_chosen_from_its_menu() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "sidebarCommand", "on": "space", "act": "newFolder" }));
    let id = part(&mut session, "sidebar")["pinned"][0]["id"].clone();
    let icons = call(&mut session, json!({ "do": "sidebarCommand", "on": "folder", "id": id, "act": "icon" }))["result"]["icons"].clone();
    call(&mut session, json!({ "do": "group", "id": id, "folder": true, "icon": icons[0] }));
    assert_eq!(part(&mut session, "sidebar")["pinned"][0]["icon"], icons[0]);
}

fn listed(session: &mut Session<Memory>, text: &str) -> Vec<String> {
    call(session, json!({ "do": "field" }));
    call(session, json!({ "do": "type", "text": text }));
    titles(&part(session, "suggestions")).into_iter().find(|(title, _)| title == "Commands").map(|(_, rows)| rows).unwrap_or_default()
}

#[test]
fn the_card_offers_what_the_page_the_tab_and_the_settings_allow() {
    let (_dir, mut session) = open();
    assert!(!listed(&mut session, "> take screenshot").contains(&"Take Screenshot".to_owned()), "a new tab has nothing to capture");
    load(&mut session, "https://a.test/", "Alpha");
    for name in
        ["Take Screenshot", "Zap Element", "Save for Later", "Show QR Code", "Bookmark All Tabs", "Set Up Tarn Again\u{2026}", "Install Extension\u{2026}"]
    {
        assert!(listed(&mut session, &format!(">{name}")).contains(&name.to_owned()), "{name}");
    }
    for name in ["Sync Now", "Close Duplicate Tabs", "Return to Pinned URL", "Ask Assistant", "New Window", "Measure"] {
        assert!(!listed(&mut session, &format!(">{name}")).contains(&name.to_owned()), "{name}");
    }
    load(&mut session, "https://a.test/", "Alpha");
    assert_eq!(listed(&mut session, ">close duplicate"), ["Close Duplicate Tabs"]);
    call(&mut session, json!({ "do": "go" }));
    assert_eq!(session.shell.duplicate_tabs(), []);
    let glass = part(&mut session, "theme")["glass"].clone();
    listed(&mut session, ">glass design");
    call(&mut session, json!({ "do": "go" }));
    assert_ne!(part(&mut session, "theme")["glass"], glass);
    listed(&mut session, ">bookmarks in sidebar");
    call(&mut session, json!({ "do": "go" }));
    assert!(!session.shell.switch_on(browser_core::prefs::SIDEBAR_BOOKMARKS));
}

#[test]
fn on_glass_the_address_is_filled_like_the_tab_in_front() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "choose", "key": "glass", "on": true }));
    load(&mut session, "https://a.test/", "Alpha");
    for light in [true, false] {
        call(&mut session, json!({ "do": "appearance", "light": light, "frosts": true }));
        for level in ["standard", "strict"] {
            let about = part(&mut session, "page")["site"]["about"].clone();
            call(&mut session, json!({ "do": "siteLevel", "about": about, "level": level }));
            let (bar, theme) = (part(&mut session, "bar"), part(&mut session, "theme"));
            assert_eq!((&bar["glass"], &bar["shield"]["tint"]), (&json!(true), &json!("muted")), "{level}: the Shield reads on the glass");
            assert!(!theme["floating"]["lifted"].as_str().unwrap().ends_with("ff"));
        }
    }
    call(&mut session, json!({ "do": "appearance", "light": false, "opaque": true }));
    assert_eq!((&part(&mut session, "bar")["glass"], &part(&mut session, "bar")["shield"]["tint"]), (&json!(false), &json!("shield")));
    call(&mut session, json!({ "do": "choose", "key": "glass", "on": false }));
    let floating = part(&mut session, "theme")["floating"].clone();
    assert_eq!(floating["lifted"], floating["raised"]);
}

#[test]
fn a_row_of_the_card_has_further_actions() {
    let (_dir, mut session) = open();
    let a = load(&mut session, "https://alpha.test/", "Alpha");
    load(&mut session, "https://beta.test/", "Beta");
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "alp" }));
    let row = part(&mut session, "suggestions")["sections"][0]["rows"][0].clone();
    assert_eq!(row["more"], true);
    let acts = call(&mut session, json!({ "do": "rowMenu", "id": row["id"] }))["result"].clone();
    let labels: Vec<&str> = acts.as_array().unwrap().iter().map(|act| act["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Switch to Tab", "Close Tab", "Copy Link"]);
    call(&mut session, json!({ "do": "rowCommand", "id": row["id"], "act": "1" }));
    assert!(!part(&mut session, "tabs").to_string().contains(&format!("\"{a}\"")));
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "alpha" }));
    let acts = call(&mut session, json!({ "do": "rowMenu", "id": "h0" }))["result"].clone();
    assert_eq!(acts[3]["label"], "Remove from History");
    call(&mut session, json!({ "do": "rowCommand", "id": "h0", "act": "3" }));
    assert!(!session.shell.suggestion_history().iter().any(|page| page.url.contains("alpha")));
}

#[test]
fn a_window_with_room_shows_the_layout_the_user_picked_and_the_sidebar_until_then() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "settingsPage", "id": "themes" }));
    for (layout, shown) in [("gesture", false), ("mac", true)] {
        call(&mut session, json!({ "do": "setting", "page": "themes", "act": "layout", "layout": layout }));
        assert_eq!(session.shell.sidebar_layout, shown, "{layout}");
    }
    call(&mut session, json!({ "do": "size", "width": 400, "height": 800 }));
    assert!(!session.shell.sidebar_layout, "a phone never has the room");
}

#[test]
fn a_stored_touch_layout_opens_as_gestures_and_stays_stored_for_the_native_shell_app() {
    let dir = tempfile::tempdir().unwrap();
    Layout::Touch.save(&Shell::<Memory>::open(dir.path()).core.disk).unwrap();
    let mut session: Session<Memory> = Session::open(dir.path(), Arc::new(|| {}));
    let page = |session: &mut Session<Memory>| {
        call(session, json!({ "do": "settingsPage", "id": "appearance" }));
        part(session, "settingsPage").to_string()
    };
    let stored = |session: &Session<Memory>| Layout::chosen(&session.shell.core.disk);
    call(&mut session, json!({ "do": "size", "width": 400, "height": 800 }));
    assert!(!page(&mut session).contains("\"layout\""), "a phone has one layout and nothing to choose");
    call(&mut session, json!({ "do": "size", "width": 1280, "height": 800 }));
    assert!(!session.shell.sidebar_layout && session.shell.notice.is_none());
    let shown = page(&mut session);
    assert!(shown.contains("\"Gestures\"") && shown.contains("\"Mac\"") && !shown.contains("\"Touch\""));
    call(&mut session, json!({ "do": "setting", "page": "themes", "act": "layout", "layout": "touch" }));
    assert_eq!(stored(&session), Some(Layout::Touch), "looking at it changes nothing");
    call(&mut session, json!({ "do": "setting", "page": "themes", "act": "layout", "layout": "mac" }));
    assert_eq!((session.shell.sidebar_layout, stored(&session)), (true, Some(Layout::Mac)));
}

#[test]
fn setup_offers_a_tablet_its_own_choices() {
    let dir = tempfile::tempdir().unwrap();
    let mut session: Session<Memory> = Session::open(dir.path(), Arc::new(|| {}));
    call(&mut session, json!({ "do": "size", "width": 1280, "height": 800 }));
    call(&mut session, json!({ "do": "setup", "act": "introDone" }));
    call(&mut session, json!({ "do": "setup", "act": "scene", "ix": 2 }));
    let tabs = |session: &mut Session<Memory>| part(session, "setup")["scene"]["tabs"].clone();
    let offered = tabs(&mut session);
    assert_eq!((&offered[0]["chosen"], &offered[1]["chosen"]), (&json!(true), &json!(false)));
    for (ix, top) in [(1, true), (0, false)] {
        call(&mut session, offered[ix]["call"].clone());
        assert_eq!((session.shell.tabs_on_top(), &tabs(&mut session)[ix]["chosen"]), (top, &json!(true)));
    }
    call(&mut session, json!({ "do": "setup", "act": "detail" }));
    let mut steps = Vec::new();
    for _ in 0..12 {
        let step = part(&mut session, "setup")["step"].clone();
        let id = step["id"].as_str().unwrap().to_owned();
        if id == "frame" {
            call(&mut session, step["groups"][0]["rows"][1]["call"].clone());
            let mut thicker = part(&mut session, "setup")["step"]["thickness"].clone();
            assert_eq!(thicker["label"], "Thickness · 4 pt");
            thicker["call"]["value"] = json!(0.5);
            call(&mut session, thicker["call"].clone());
            assert_eq!(part(&mut session, "setup")["step"]["stage"]["margin"], 6);
            call(&mut session, step["groups"][0]["rows"][1]["call"].clone());
        }
        if id == "habits" {
            assert_eq!(step["preview"], "1 of 3 on");
            call(&mut session, step["groups"][0]["rows"][0]["call"].clone());
        }
        steps.push(id);
        if steps.last().is_some_and(|id| id == "ready") {
            break;
        }
        call(&mut session, step["primary"]["call"].clone());
    }
    assert!(steps.contains(&"habits".to_owned()) && steps.contains(&"frame".to_owned()), "{steps:?}");
    let style = part(&mut session, "tablet")["style"].clone();
    assert_eq!((&style["frame"]["page"], &style["dim"]), (&json!(4), &json!(true)));
}

#[test]
fn the_hidden_sidebar_slides_in_while_the_pointer_rests_at_the_edge() {
    use std::time::{Duration, Instant};
    let (_dir, mut session) = open();
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let moved = |x: f32| json!({ "do": "edge", "x": x, "y": 300., "reach": 280., "top": 0., "bottom": 800. });
    assert_eq!(session.call_at(&moved(4.), at(0))["effects"], json!([]), "only once the user asked for it");
    session.shell.set_auto_hide_sidebar(true);
    let waits = session.call_at(&moved(4.), at(10));
    assert_eq!((&waits["effects"][0]["do"], &waits["effects"][0]["call"]), (&json!("later"), &json!({ "do": "edge", "due": true })));
    session.call_at(&json!({ "do": "edge", "due": true }), at(200));
    assert_eq!((&part(&mut session, "tablet")["peeking"], &part(&mut session, "tablet")["sidebar"]), (&json!(true), &json!(false)));
    session.call_at(&moved(500.), at(300));
    session.call_at(&json!({ "do": "edge", "due": true }), at(1000));
    assert_eq!(part(&mut session, "tablet")["peeking"], false);
}

#[test]
fn a_tab_the_pointer_rests_on_shows_its_card() {
    use std::time::{Duration, Instant};
    let (_dir, mut session) = open();
    let a = load(&mut session, "https://a.test/news", "Alpha");
    load(&mut session, "https://b.test/", "Beta");
    let start = Instant::now();
    let hover = |on: bool| json!({ "do": "hover", "tab": a, "on": on });
    session.call_at(&hover(true), start);
    assert_eq!(part(&mut session, "tablet")["card"], Value::Null);
    let shown = session.call_at(&json!({ "do": "hover", "due": true }), start + Duration::from_millis(700));
    assert_eq!(shown["effects"][0]["name"], "snapshotRect");
    let card = part(&mut session, "tablet")["card"].clone();
    assert_eq!((&card["title"], &card["detail"]), (&json!("Alpha"), &json!("a.test/news")));
    call(&mut session, hover(false));
    assert_eq!(part(&mut session, "tablet")["card"], Value::Null);
}

fn run_listed(session: &mut Session<Memory>, name: &str) -> Value {
    assert_eq!(listed(session, &format!(">{name}")).first().map(String::as_str), Some(name));
    call(session, json!({ "do": "go" }))["effects"].clone()
}

/// A shared file takes the place of the one this process shared before.
static SHARING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_card_opens_a_file_the_source_and_what_belongs_to_the_spaces() {
    let _alone = SHARING.lock();
    let (_dir, mut session) = open();
    let picks =
        |effects: &Value, does: &str| effects.as_array().unwrap().iter().any(|e| e["do"] == "pickFile" && e["call"]["do"] == does && e["pick"]["max"].is_u64());
    assert!(picks(&run_listed(&mut session, "Open File\u{2026}"), "openFile"));
    assert!(picks(&call(&mut session, json!({ "do": "key", "keys": "ctrl+o" }))["effects"], "openFile"));
    assert!(picks(&run_listed(&mut session, "Import Space\u{2026}"), "spaceFile"));
    for name in ["Share Space\u{2026}", "Share All Spaces\u{2026}"] {
        assert!(run_listed(&mut session, name).as_array().unwrap().iter().any(|e| e["do"] == "shareFile"), "{name}");
    }
    assert!(run_listed(&mut session, "Restore Snapshot\u{2026}").as_array().unwrap().iter().any(|e| e["screen"] == "spaces"));
    assert!(run_listed(&mut session, "Refresh Live Clips").as_array().unwrap().iter().any(|e| e["screen"] == "easels"));
    load(&mut session, "https://a.test/", "Alpha");
    assert!(run_listed(&mut session, "View Page Source").as_array().unwrap().iter().any(|e| e["name"] == "readSource"));
    assert!(!listed(&mut session, ">Measure").contains(&"Measure".to_owned()));
    session.shell.set_setting_on("developer_tools", true);
    assert!(listed(&mut session, ">Measure").contains(&"Measure".to_owned()));
    call(&mut session, json!({ "do": "private", "on": true }));
    for name in ["Share Space\u{2026}", "Share All Spaces\u{2026}", "Import Space\u{2026}", "Restore Snapshot\u{2026}"] {
        assert!(!listed(&mut session, &format!(">{name}")).contains(&name.to_owned()), "{name}");
    }
}

#[test]
fn the_menu_of_the_spaces_reaches_their_files_and_the_profiles() {
    let _alone = SHARING.lock();
    let (_dir, mut session) = open();
    let shown = part(&mut session, "spaces")["menu"].clone();
    let labels = |acts: &Value| acts.as_array().unwrap().iter().map(|a| a["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(labels(&shown["acts"]), ["Edit Space\u{2026}", "Share Space\u{2026}", "Share All Spaces\u{2026}", "Import Space\u{2026}"]);
    for act in &shown["acts"].as_array().unwrap()[1..3] {
        assert_eq!(call(&mut session, act["call"].clone())["effects"][0]["do"], "shareFile", "{act}");
    }
    let profiles = shown["profiles"]["items"].as_array().unwrap();
    assert_eq!((&profiles[0]["checked"], &profiles.last().unwrap()["opens"]), (&json!(true), &json!("settings:profile")));
    call(&mut session, json!({ "do": "private", "on": true }));
    let shown = part(&mut session, "spaces")["menu"].clone();
    assert_eq!((&shown["acts"], &shown["profiles"]["items"][0]["checked"]), (&json!([]), &json!(false)));
    let refused = call(&mut session, json!({ "do": "setting", "act": "shareSpaces" }));
    assert!(refused["parts"]["prompts"]["notice"]["text"].as_str().unwrap().starts_with("Switch to a space"), "{refused}");
}

#[test]
fn a_start_page_lists_local_servers_only_with_the_developer_tools_on() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "newTab" }));
    assert_eq!(part(&mut session, "start")["servers"], Value::Null);
    session.shell.set_setting_on("developer_tools", true);
    session.shell.local_servers = Some(vec![3000]);
    let servers = part(&mut session, "start")["servers"].clone();
    assert_eq!(
        (&servers["title"], &servers["acts"][0]["label"], &servers["acts"][1]["label"]),
        (&json!("Local servers"), &json!("localhost:3000"), &json!("Refresh"))
    );
    call(&mut session, servers["acts"][0]["call"].clone());
    assert_eq!(session.shell.active_url(), "http://localhost:3000/");
    session.shell.local_servers = None;
    let started = call(&mut session, json!({ "do": "newTab" }));
    assert_eq!(started["parts"]["start"]["servers"]["title"], "Looking for local servers\u{2026}");
}

/// Spaces Home and Work, Work in a dark theme of its own, seen from Home in the dark.
fn two_spaces(work: ThemeRef) -> (tempfile::TempDir, Session<Memory>) {
    let (dir, mut session) = open();
    let mut draft = session.shell.space_draft(None);
    draft.name = "Work".into();
    assert!(session.shell.save_space(&draft));
    let id = session.shell.model.spaces[1].space.id;
    session.shell.core.disk.set_space_theme(id, Some(&work.key())).unwrap();
    session.shell.model.reload_spaces(&session.shell.core);
    call(&mut session, json!({ "do": "space", "ix": 0 }));
    (dir, session)
}

fn pull(session: &mut Session<Memory>, ix: Value, share: f64) -> Value {
    call(session, json!({ "do": "spacePull", "ix": ix, "share": share }))
}

#[test]
fn the_colours_blend_on_the_way_to_the_next_space_and_security_keeps_those_of_the_one_shown() {
    let (_dir, mut session) = two_spaces(ThemeRef::BuiltIn("lake"));
    let own = part(&mut session, "theme");
    let half = pull(&mut session, json!(1), 0.5);
    let way = half["parts"]["theme"].clone();
    assert_eq!(half["parts"].as_object().unwrap().len(), 1, "nothing else is drawn again");
    assert_ne!(way["colors"], own["colors"]);
    for kept in ["secure", "panels"] {
        assert_eq!(way[kept], own[kept], "{kept}");
    }
    assert_eq!((&way["onGlass"]["address"], &way["floating"]["raised"]), (&own["onGlass"]["address"], &own["floating"]["raised"]));
    assert_eq!(pull(&mut session, Value::Null, 0.5)["parts"]["theme"], own, "let go, the space's own colours are back");
    let mut whole = pull(&mut session, json!(1), 1.0)["parts"]["theme"]["colors"].clone();
    assert_eq!(whole["banner"].take(), own["colors"]["banner"]);
    let there = call(&mut session, json!({ "do": "space", "ix": 1 }))["parts"]["theme"].clone();
    whole["banner"] = there["colors"]["banner"].clone();
    assert_eq!(whole, there["colors"], "a switch ends the pull");
    assert_ne!(pull(&mut session, json!(0), 0.6)["parts"]["theme"]["colors"], there["colors"], "the space left fades out");
}

#[test]
fn nothing_blends_between_dark_and_light_with_a_private_space_or_with_less_motion() {
    let (_dir, mut session) = two_spaces(ThemeRef::LIGHT);
    assert_eq!(pull(&mut session, json!(1), 0.5)["parts"], json!({}), "from dark to light");
    let (_dir, mut session) = two_spaces(ThemeRef::BuiltIn("lake"));
    call(&mut session, json!({ "do": "appearance", "still": true }));
    assert_eq!(pull(&mut session, json!(1), 0.5)["parts"], json!({}), "with less motion");
    call(&mut session, json!({ "do": "appearance", "still": false }));
    call(&mut session, json!({ "do": "private", "on": true }));
    let private = session.shell.model.space_ix;
    assert_eq!(pull(&mut session, json!(1), 0.5)["parts"], json!({}), "out of a private space");
    call(&mut session, json!({ "do": "space", "ix": 1 }));
    assert_eq!(pull(&mut session, json!(private), 0.5)["parts"], json!({}), "into one");
    assert_eq!(pull(&mut session, json!(99), 0.5)["parts"], json!({}), "to none");
}

#[test]
fn a_swipe_leads_to_the_space_beside_only_when_far_or_fast_enough() {
    let (_dir, mut session) = two_spaces(ThemeRef::DARK);
    assert_eq!(call(&mut session, json!({ "do": "spacesBeside" }))["result"], json!({ "previous": null, "next": 1 }));
    let mut swipe = |x: f64, vx: f64| call(&mut session, json!({ "do": "spaceSwipe", "x": x, "vx": vx, "width": 300 }))["result"].clone();
    assert_eq!((swipe(-150., 0.), swipe(-40., -1200.)), (json!(1), json!(1)));
    assert_eq!((swipe(-40., 0.), swipe(-40., 1200.), swipe(150., 0.)), (Value::Null, Value::Null, Value::Null));
}

#[test]
fn the_ring_shows_what_runs_and_a_check_mark_for_a_moment_after_the_last_one() {
    let (_dir, mut session) = open();
    let tab = load(&mut session, "https://a.test/", "Alpha");
    let tell = |session: &mut Session<Memory>, data: Value| call(session, json!({ "do": "event", "view": tab, "name": "download", "data": data }));
    let ring = |session: &mut Session<Memory>| part(session, "sidebar")["ring"].clone();
    assert_eq!(ring(&mut session), Value::Null);
    tell(&mut session, json!({ "id": "1", "state": "started", "name": "a.zip" }));
    assert_eq!(ring(&mut session), json!({ "unknown": true, "label": "Downloads, 1 running" }));
    tell(&mut session, json!({ "id": "1", "state": "progress", "done": 42, "total": 100 }));
    assert_eq!(ring(&mut session), json!({ "share": 0.42, "label": "Downloads, 1 running" }));
    call(&mut session, json!({ "do": "panel", "id": "menu" }));
    let library = part(&mut session, "panel")["library"].clone();
    let entry = library.as_array().unwrap().iter().find(|act| act["opens"] == "downloads").unwrap().clone();
    assert_eq!(entry["ring"]["share"], json!(0.42), "the menu's entry shows the same");
    let done = tell(&mut session, json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }));
    assert_eq!(ring(&mut session), json!({ "saved": true, "label": "Downloads, saved" }));
    let later: Vec<_> = done["effects"].as_array().unwrap().iter().filter(|effect| effect["call"] == json!({ "do": "wake" })).cloned().collect();
    assert_eq!(later, [json!({ "do": "later", "ms": 1300, "call": { "do": "wake" } })]);
    session.call_at(&json!({ "do": "wake" }), Instant::now());
    assert_eq!(ring(&mut session)["saved"], true, "another wake leaves it");
    session.call_at(&json!({ "do": "wake" }), Instant::now() + Duration::from_millis(1300));
    assert_eq!(ring(&mut session), Value::Null);
}

#[test]
fn no_check_mark_for_a_private_download_elsewhere_or_beside_a_warning() {
    let (_dir, mut session) = open();
    let tab = load(&mut session, "https://a.test/", "Alpha");
    let tell = |session: &mut Session<Memory>, view: &str, data: Value| call(session, json!({ "do": "event", "view": view, "name": "download", "data": data }));
    let ring = |session: &mut Session<Memory>| part(session, "sidebar")["ring"].clone();
    tell(&mut session, &tab, json!({ "id": "1", "state": "started", "name": "a.zip" }));
    tell(&mut session, &tab, json!({ "id": "2", "state": "started", "name": "b.zip" }));
    tell(&mut session, &tab, json!({ "id": "2", "state": "flagged", "host": "bad.test" }));
    tell(&mut session, &tab, json!({ "id": "1", "state": "finished", "name": "a.zip" }));
    assert_eq!(ring(&mut session), Value::Null, "one still waits on its warning");
    tell(&mut session, &tab, json!({ "id": "2", "state": "failed", "name": "b.zip" }));
    tell(&mut session, &tab, json!({ "id": "3", "state": "started", "name": "c.command" }));
    tell(&mut session, &tab, json!({ "id": "3", "state": "failed", "name": "c.command" }));
    assert_eq!(ring(&mut session), Value::Null, "a failed one is not saved");
    call(&mut session, json!({ "do": "private", "on": true }));
    let hidden = load(&mut session, "https://b.test/", "Beta");
    tell(&mut session, &hidden, json!({ "id": "4", "state": "started", "name": "d.zip" }));
    tell(&mut session, &hidden, json!({ "id": "4", "state": "finished", "name": "d.zip" }));
    assert_eq!(ring(&mut session)["saved"], true);
    call(&mut session, json!({ "do": "space", "ix": 0 }));
    assert_eq!(ring(&mut session), Value::Null, "outside, nothing tells of it");
}

#[test]
fn a_dragged_tab_taps_once_as_it_snaps_in_and_not_between_the_rows_of_one_folder() {
    let (_dir, mut session) = open();
    let tabs = ["a", "b", "c"].map(|name| load(&mut session, &format!("https://{name}.test/"), name));
    let [a, b, c] = &tabs;
    call(&mut session, json!({ "do": "sidebarCommand", "on": "space", "act": "newFolder" }));
    let folder = part(&mut session, "sidebar")["pinned"][0]["id"].clone();
    for tab in [a, b] {
        call(&mut session, json!({ "do": "drop", "tab": tab, "kind": "pinned", "folder": folder }));
    }
    let taps = |answer: &Value| answer["effects"].as_array().unwrap().contains(&json!({ "do": "haptic", "kind": "light" }));
    let mut over = |drop: Value| taps(&call(&mut session, json!({ "do": "dragOver", "drop": drop })));
    let on = |target: &str| json!({ "do": "drop", "tab": c, "target": target, "below": false });
    let into = json!({ "do": "drop", "tab": c, "kind": "pinned", "folder": folder });
    let favourites = json!({ "do": "drop", "tab": c, "kind": "tile" });
    assert_eq!([over(on(a)), over(on(b)), over(into.clone())], [true, false, false]);
    assert_eq!([over(json!(null)), over(into.clone()), over(favourites.clone()), over(favourites)], [false, true, true, false]);
    assert!(!over(json!({ "do": "drop", "tab": c, "kind": "tab" })), "the bare list holds nothing");
    assert!(!over(json!({ "do": "drop", "tab": "n999", "kind": "tile" })), "nor does a tab that is gone");
    let split = |act: &str, x: f64| json!({ "do": "split", "act": act, "tab": a, "x": x, "y": 0.5 });
    let halves = [split("over", 0.2), split("over", 0.8)].map(|over| taps(&call(&mut session, over)));
    assert_eq!(halves, [true, false]);
    assert!(taps(&call(&mut session, json!({ "do": "dragOver", "drop": into }))));
    call(&mut session, json!({ "do": "drop", "tab": c, "target": a }));
    assert!(taps(&call(&mut session, json!({ "do": "dragOver", "drop": on(b) }))), "the next drag starts anew");
}
