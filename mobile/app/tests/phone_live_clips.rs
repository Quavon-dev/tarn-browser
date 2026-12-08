// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex};

use nsh_core::MountItem;
use nsh_engine::{EngineConfig, Root};
use serde_json::Value;

#[test]
fn opening_an_easel_takes_its_live_clips_again_in_a_hidden_view_of_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = nsh_testing::Headless::start(config).unwrap();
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

    let store = store::Store::open(dir.path()).unwrap();
    let profile = store.profiles().unwrap()[0].id;
    let png = engine::favicon::png_from_premultiplied(40, 30, vec![255; 40 * 30 * 4]).unwrap();
    browser_core::easel::add_clip(&store, profile, png, "https://news.test/today").unwrap();
    let easel = store.easels(profile).unwrap()[0].id;
    let clip = store.easel_items(profile, easel).unwrap()[0].id;
    browser_core::easel::set_live(&store, profile, clip, true).unwrap();

    app.press("label:Menu").unwrap();
    app.wait_for("label:Easels").unwrap();
    app.press("label:Easels").unwrap();
    app.wait_for("label:Refresh Live Clips").expect("an easel with a live clip offers Refresh Live Clips");
    assert!(app.screen().matches("label:Stop Live").unwrap(), "the live clip's card offers Stop Live");
    app.run_for(std::time::Duration::from_millis(100)).unwrap();
    assert!(
        props.lock().unwrap().iter().any(|(n, v)| n == "tab" && v.as_str().is_some_and(|t| t.starts_with("live"))),
        "opening the easel loads its live clip"
    );

    let props = props.lock().unwrap();
    let prop = |name: &str| props.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
    let load = prop("load");
    assert_eq!(load["url"].as_str(), Some("https://news.test/today"));
    assert_eq!(load["opener"], load["url"], "judged as a page's load, never as the user's own");
    let store_id = prop("profile");
    let store_id = store_id.as_str().unwrap();
    assert!(uuid::Uuid::try_parse(store_id).is_ok(), "the profile's own store, not a temporary one: {store_id}");
    assert_eq!(prop("browse"), Value::Bool(true), "no downloads, and nothing `Refresh::may_load` refuses");
}
