// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

#[test]
fn site_css_typed_in_the_site_sheet_is_saved() {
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
    app.press("label:Menu").unwrap();
    app.wait_for("label:Shield and Settings for This Site").unwrap();
    app.press("label:Shield and Settings for This Site").unwrap();
    app.wait_for("id:Site CSS").unwrap();
    app.type_text("id:Site CSS", "h1 {\n  color: red;\n}").unwrap();
    app.press("label:Save CSS").unwrap();
    app.wait_for("Site CSS saved").unwrap();
}
