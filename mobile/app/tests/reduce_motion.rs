// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn the_reduce_motion_setting_holds_the_address_field_still() {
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
    app.wait_for("label:Motion and tips").unwrap();
    app.press("label:Motion and tips").unwrap();
    app.wait_for("label:Reduce motion: Off").unwrap();
    app.wait_for("label:Haptics: On").unwrap();
    assert_eq!(app.screen().count("label:Accent"), Ok(0), "mobile shows the motion switch without the accent picker");
    app.press("label:Reduce motion: Off").unwrap();
    app.wait_for("label:Reduce motion: On").unwrap();
    app.press("label:Close Settings").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();

    app.press_key("mod+l").unwrap();
    app.wait_for("id:palette-field").unwrap();
    app.clear("id:palette-field").unwrap();
    app.type_text("id:palette-field", "view-source:https://a.test").unwrap();
    app.submit("id:palette-field").unwrap();
    app.wait_for(browser_core::palette::INVALID_ADDRESS).unwrap();
}
