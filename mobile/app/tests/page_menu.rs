// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

#[test]
fn the_page_menu_shows_tiles_and_opens_capture_and_more_in_place() {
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
    app.wait_for("label:Address: example.com").unwrap();

    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    for entry in ["Share…", "Copy Clean Link", "Reader", "Shield and Settings for This Site", "Save to Reading List", "History", "Reading List"] {
        assert!(app.screen().matches(&format!("label:{entry}")).unwrap(), "the menu shows {entry}");
    }
    assert!(app.screen().enabled("label:Copy Clean Link").unwrap(), "a web page's link can be copied");
    assert!(!app.screen().matches("label:Take Screenshot").unwrap(), "capture waits in its submenu");

    app.press("label:Capture").unwrap();
    app.wait_for("label:Take Screenshot").unwrap();
    for entry in ["Capture Area", "Capture Element", "Capture Full Page"] {
        assert!(app.screen().matches(&format!("label:{entry}")).unwrap(), "Capture lists {entry}");
    }
    assert!(app.screen().shows("Screenshot"), "the submenu row shows its short name");
    assert!(!app.screen().matches("label:History").unwrap(), "the submenu replaces the menu");
    app.press("label:Back to Menu").unwrap();
    app.wait_for("label:History").unwrap();
    assert!(!app.screen().matches("label:Take Screenshot").unwrap());

    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    for entry in ["Find in Tabs", "Spaces and Profiles", "Extensions", "Open File…", "New Tab"] {
        assert!(app.screen().matches(&format!("label:{entry}")).unwrap(), "More lists {entry}");
    }
    app.press("label:Spaces and Profiles").unwrap();
    app.wait_for_gone("label:Find in Tabs", WAIT).unwrap();
    app.back().unwrap();
    app.wait_for("label:Find in Tabs").expect("Back from a sheet opened in More returns to More");
    app.back().unwrap();
    app.wait_for("label:History").expect("Back returns from a submenu to the menu");
    app.back().unwrap();
    app.wait_for_gone("label:Find in Page", WAIT).expect("and then closes the menu");

    app.press("label:Menu").unwrap();
    app.press("label:Capture").unwrap();
    app.wait_for("label:Take Screenshot").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:Take Screenshot", WAIT).unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("label:History").expect("the menu opens on its first page again");
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:History", WAIT).unwrap();

    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Find in Tabs").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:Find in Tabs", WAIT).unwrap();
    app.press("label:Tabs 1").unwrap();
    app.wait_for("label:example.com").unwrap();
    app.long_press("label:example.com").unwrap();
    app.wait_for("label:Find in Tabs").unwrap();
    app.press("label:Find in Tabs").unwrap();
    app.wait_for("label:Back to Menu").unwrap();
    app.back().unwrap();
    app.wait_for("label:History").expect("a menu closed on More opens on its first page later");
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:History", WAIT).unwrap();

    app.set_viewport(Size::new(Points(1180.), Points(820.))).unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("id:popover").expect("a wide window shows the menu as a card");
    assert!(app.screen().matches("label:Find in Page").unwrap(), "the card holds the same menu");
    assert!(!app.screen().matches("label:Done").unwrap(), "the card is no sheet");
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Back to Menu").unwrap();
    app.wait_for("label:History").unwrap();
    app.back().unwrap();
    app.wait_for_gone("id:popover", WAIT).unwrap();
}
