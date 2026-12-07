// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex};

use nsh_core::MountItem;
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use serde_json::Value;

fn settings(app: &mut Headless, search: &str, hit: &str) {
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.type_text("label:Search settings", search).unwrap();
    app.wait_for(&format!("label:{hit}")).unwrap();
    app.press(&format!("label:{hit}")).unwrap();
}

#[test]
fn browse_for_me_loads_the_search_in_a_hidden_view_of_its_own_store() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    let props: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let seen = props.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::ComponentProps { props, .. } = item {
                seen.lock().unwrap().extend(props.iter().filter_map(|(name, value)| Some((name.to_string(), value.clone()?))));
            }
        }
    });
    app.wait_for("label:Get started").unwrap();
    if app.screen().matches("label:Skip Intro").unwrap() {
        app.press("label:Skip Intro").unwrap();
    }
    app.press("label:Get started").unwrap();
    app.wait_for("label:Skip").unwrap();
    app.press("label:Skip").unwrap();

    settings(&mut app, "AI", "AI");
    app.press("label:Use the assistant in this profile: Off").unwrap();
    app.wait_for("label:Browse for Me: Off").expect("Browse for Me is off by default");
    app.press("label:Browse for Me: Off").unwrap();
    app.wait_for("label:Browse for Me: On").unwrap();
    app.press("label:Done").unwrap();

    app.press("label:Menu").unwrap();
    app.wait_for("label:Ask Assistant").unwrap();
    app.press("label:Ask Assistant").unwrap();
    app.wait_for("label:Browse for Me").unwrap();
    app.type_text("label:Ask anything, or type / for commands", "tide tables").unwrap();
    app.press("label:Browse for Me").unwrap();
    app.wait_for("Searching DuckDuckGo…").expect("the chat says what it does");

    let props = props.lock().unwrap();
    let prop = |name: &str| props.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
    assert!(props.iter().any(|(n, v)| n == "tab" && v.as_str().is_some_and(|t| t.starts_with("browse"))), "the run gets its own view");
    let store = prop("profile");
    let store = store.as_str().unwrap();
    assert!(store.strip_prefix("burner:").is_some_and(|id| id.len() == 32), "a temporary store of its own: {store}");
    let load = prop("load");
    let url = load["url"].as_str().unwrap();
    assert!(url.starts_with("https://duckduckgo.com/") && url.contains("tide"), "the search loads first: {url}");
    assert_eq!(load["opener"].as_str(), Some(url), "judged as a page's pop-up, never as the user's own load");
    assert_eq!(prop("level").as_str(), Some("standard"));
    assert_eq!(prop("browse"), Value::Bool(true), "the component refuses downloads and what `Browse::may_load` refuses");
}
