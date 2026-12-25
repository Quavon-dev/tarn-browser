// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::platform::{Idiom, Os};
use nsh_core::{Command, ViewKind};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn return_answers_a_pages_dialog_while_a_button_behind_has_the_focus() {
    let dir = tempfile::tempdir().unwrap();
    let store = store::Store::open(dir.path()).unwrap();
    store.create_first_profile("Personal", "test", "Home", &browser_core::onboarding::FRESH).unwrap();
    browser_core::onboarding::finish(&store).unwrap();
    drop(store);
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    app.press("label:New Tab").unwrap();
    app.type_text("id:address", "example.com").unwrap();
    app.submit("id:address").unwrap();
    app.set_environment("pointer", |e| (e.os, e.idiom) = (Os::MacOs, Idiom::Desktop)).unwrap();
    let page = app.screen().layout_nodes().into_iter().find(|n| n.kind == ViewKind::Native).expect("the page").id;
    let prompt = serde_json::json!({ "id": 1, "kind": "confirm", "origin": "https://example.com", "message": "Sure?" });
    app.press_key("tab").unwrap();
    app.native_event(&format!("view:{page}"), "prompt", prompt).unwrap();
    app.wait_for("Sure?").unwrap();
    app.press_key("enter").unwrap();
    assert!(!app.screen().matches("Sure?").unwrap(), "Return answered the page's question");
    let accepted = app
        .screen()
        .commands()
        .iter()
        .any(|(_, command)| matches!(command, Command::Native { name, args } if &**name == "answer" && args["id"] == 1 && args["accept"] == true));
    assert!(accepted, "Return accepted the page's question");
}
