// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, point};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

#[test]
fn an_easel_is_made_noted_on_and_deleted_from_the_page_menu() {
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
    app.wait_for("label:Menu").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("label:Easels").unwrap();
    app.press("label:Easels").unwrap();
    app.wait_for(browser_core::easel::EMPTY).unwrap();
    app.type_text("label:New easel", "Ideas").unwrap();
    app.press("label:New Easel").unwrap();
    app.wait_for("label:Delete Ideas").expect("New Easel makes and opens the easel");
    app.wait_for(browser_core::easel::EMPTY_EASEL).unwrap();
    app.type_text("label:Write a note", "Milk and bread").unwrap();
    app.press("label:Add Note").unwrap();
    app.wait_for("Milk and bread").unwrap();
    app.wait_for_gone(browser_core::easel::EMPTY_EASEL, WAIT).unwrap();
    let at = |app: &Headless| {
        let node = app.screen().layout_nodes().into_iter().find(|n| n.test_id.as_deref().is_some_and(|t| t.starts_with("easel-item-")) && !n.hidden);
        node.map(|n| n.bounds.origin).unwrap()
    };
    let before = at(&app);
    app.drag("label:Move Note", point(Points(60.), Points(40.)), Default::default()).unwrap();
    app.run_for(std::time::Duration::from_millis(300)).unwrap();
    let after = at(&app);
    assert!(after.x.0 > before.x.0 && after.y.0 > before.y.0, "a dragged note moves and stays where it was dropped: {before:?} -> {after:?}");
    app.wait_for("Milk and bread").unwrap();
    app.press("label:Remove").unwrap();
    app.wait_for_gone("Milk and bread", WAIT).unwrap();
    app.press("label:Delete Ideas").unwrap();
    app.wait_for("Delete Ideas?").expect("Tarn draws the confirmation");
    app.run_for(browser_core::prompts::BYPASS_DELAY).unwrap();
    app.press("label:Delete").unwrap();
    app.wait_for(browser_core::easel::EMPTY).unwrap();
}
