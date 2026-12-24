// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size, point};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn open(app: &mut Headless, url: &str, host: &str) {
    app.press_key("mod+t").unwrap();
    app.wait_for("id:palette-field").unwrap();
    app.type_text("id:palette-field", url).unwrap();
    app.submit("id:palette-field").unwrap();
    app.wait_for_gone("id:palette-field", WAIT).unwrap();
    app.wait_for(&format!("label:{host}")).unwrap();
}

#[test]
fn a_tab_swiped_onto_the_page_splits_it_on_that_side_in_the_mac_layout() {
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
    app.set_viewport(Size::new(Points(1376.), Points(1032.))).unwrap();
    app.wait_for("label:Menu").unwrap();
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Mac").unwrap();
    app.press("label:Mac").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.press("label:Close Settings").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();

    open(&mut app, "example.com", "example.com");
    open(&mut app, "example.org", "example.org");
    app.drag("label:example.com", point(Points(0.), Points(40.)), Default::default()).unwrap();
    assert!(!app.screen().shows("Split on the left") && !app.screen().shows("Split on the right"), "an upright drag shows no drop zone");
    assert!(!app.screen().matches("id:pane").unwrap(), "an upright drag splits nothing");
    let first = |app: &Headless, text: &str| app.screen().texts().iter().position(|t| *t == text).unwrap();
    assert!(first(&app, "example.org") < first(&app, "example.com"), "the newer tab is listed first");
    app.drag_and_hold("label:example.com", point(Points(300.), Points(0.)), Default::default()).unwrap();
    app.wait_for("Split on the left").unwrap();
    app.drop_held().unwrap();
    app.wait_for("id:pane >> nth=1").unwrap();
    assert!(first(&app, "example.com") < first(&app, "example.org"), "the swiped tab takes the left pane, and its split row lists it first");
    assert!(!app.screen().shows("Split on the left"), "the drop zone goes with the drop");
}
