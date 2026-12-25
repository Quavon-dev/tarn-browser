// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use nsh_core::geometry::{Points, Size};
use nsh_core::platform::{Idiom, Os};
use nsh_core::{Command, ViewKind};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn return_answers_a_pages_dialog_but_not_through_a_confirmation_over_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store::Store::open(dir.path()).unwrap();
    store.create_first_profile("Personal", "test", "Home", &browser_core::onboarding::FRESH).unwrap();
    browser_core::onboarding::finish(&store).unwrap();
    store.set_setting(browser_core::layout::SETTING, "mac").unwrap();
    let profile = store.profiles().unwrap()[0].id;
    let space = store.spaces(profile).unwrap()[0].id;
    let folder = store.create_folder(space, None, "Work").unwrap().id;
    store.create_tab(space, store::TabKind::Pinned, Some(folder), "https://example.org/", "Later").unwrap();
    drop(store);
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.set_viewport(Size::new(Points(1376.), Points(1032.))).unwrap();
    app.wait_for("label:Search or enter address").unwrap();
    app.press("label:Search or enter address").unwrap();
    app.type_text("id:palette-field", "example.com").unwrap();
    app.submit("id:palette-field").unwrap();
    app.set_environment("pointer", |e| (e.os, e.idiom) = (Os::MacOs, Idiom::Desktop)).unwrap();
    let page = app.screen().layout_nodes().into_iter().find(|n| n.kind == ViewKind::Native).expect("the page").id;
    let prompt = serde_json::json!({ "id": 1, "kind": "confirm", "origin": "https://example.com", "message": "Sure?" });
    app.press_key("tab").unwrap();
    app.native_event(&format!("view:{page}"), "prompt", prompt).unwrap();
    app.wait_for("Sure?").unwrap();
    for key in ["enter", "escape"] {
        app.long_press("label:Work").unwrap();
        app.press("label:Delete Folder…").unwrap();
        app.wait_for("Delete this folder?").unwrap();
        app.wait(Duration::from_millis(900)).unwrap();
        app.press_key("shift+tab").unwrap();
        app.press_key("shift+tab").unwrap();
        app.press_key(key).unwrap();
        assert!(!app.screen().matches("Delete this folder?").unwrap(), "{key} on Cancel closed the confirmation");
        assert!(app.screen().matches("Sure?").unwrap(), "{key} left the page's question");
        assert!(!app.screen().commands().iter().any(|(_, c)| matches!(c, Command::Native { name, .. } if &**name == "answer")));
    }
    app.press_key("enter").unwrap();
    assert!(!app.screen().matches("Sure?").unwrap(), "Return answered the page's question");
    let accepted = app.screen().commands().iter().any(|(id, command)| {
        *id == page && matches!(command, Command::Native { name, args } if &**name == "answer" && args["id"] == 1 && args["accept"] == true)
    });
    assert!(accepted, "Return accepted the page's question");

    let prompt = serde_json::json!({ "id": 2, "kind": "text", "origin": "https://example.com", "message": "Name?", "default": "" });
    app.native_event(&format!("view:{page}"), "prompt", prompt).unwrap();
    app.wait_for("Name?").unwrap();
    app.type_text("id:Answer", "Ada").unwrap();
    app.long_press("label:Work").unwrap();
    app.press("label:Delete Folder…").unwrap();
    app.wait_for("Delete this folder?").unwrap();
    app.wait(Duration::from_millis(900)).unwrap();
    app.press_key("shift+tab").unwrap();
    app.press_key("shift+tab").unwrap();
    app.press_key("enter").unwrap();
    assert!(!app.screen().matches("Delete this folder?").unwrap(), "Return on Cancel closed the confirmation");
    app.submit("id:Answer").unwrap();
    let kept = app.screen().commands().iter().any(|(id, command)| {
        *id == page && matches!(command, Command::Native { name, args } if &**name == "answer" && args["id"] == 2 && args["text"] == "Ada")
    });
    assert!(kept, "the typed answer outlived the confirmation");
}
