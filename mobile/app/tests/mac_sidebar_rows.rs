// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

#[test]
fn the_tablet_sidebar_builds_only_the_rows_near_its_view_and_the_active_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = store::Store::open(dir.path()).unwrap();
    let profile = store.create_first_profile("Personal", "rows", "Home", &browser_core::onboarding::FRESH).unwrap();
    let space = store.spaces(profile.id).unwrap()[0].id;
    for n in 0..200 {
        store.create_tab(space, store::TabKind::Ephemeral, None, &format!("https://row{n:03}.test/"), &format!("Row {n:03}")).unwrap();
    }
    store.set_setting(browser_core::prefs::NEW_TAB_START_PAGE.key, "off").unwrap();
    drop(store);
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:Get started").unwrap();
    if app.screen().matches("label:Skip Intro").unwrap() {
        app.press("label:Skip Intro").unwrap();
    }
    app.press("label:Get started").unwrap();
    app.wait_for("label:Skip").unwrap();
    app.press("label:Skip").unwrap();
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

    app.wait_for("Row 001").unwrap();
    let built = |app: &mut Headless| {
        let screen = app.screen();
        (0..200).filter(|n| screen.shows(&format!("Row {n:03}"))).collect::<Vec<_>>()
    };
    let top = built(&mut app);
    assert!(top.contains(&0) && top.contains(&20), "the rows in view are built: {top:?}");
    assert!(!top.contains(&150), "a row far below the view stands as a spacer: {top:?}");
    assert!(top.contains(&199), "the last row stays built for focus and drops: {top:?}");

    app.press("Row 005").unwrap();
    app.scroll("Row 005", Points(4000.)).unwrap();
    app.wait_for("Row 150").unwrap();
    let bottom = built(&mut app);
    assert!(bottom.contains(&5), "the active row stays built off screen: {bottom:?}");
    assert!(!bottom.contains(&20), "a row scrolled far out of view becomes a spacer: {bottom:?}");
}
