// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use tarn_nsh_shared::controls::{Density, density};

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn a_tablet_switches_to_the_mac_layout_and_back() {
    let dir = tempfile::tempdir().unwrap();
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
    app.wait_for("label:Tabs 1").unwrap();
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.wait_for("label:Appearance").unwrap();
    app.scroll("label:Appearance", Points(800.)).unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Match system appearance: On").unwrap();
    assert!(!app.screen().matches("label:Mac").unwrap(), "a phone offers no layout choice");
    app.press("Done").unwrap();
    app.wait_for_gone("label:Match system appearance: On", WAIT).unwrap();

    app.set_viewport(Size::new(Points(1032.), Points(1376.))).unwrap();
    app.wait_for("label:Menu").unwrap();
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Mac").unwrap();
    app.press("label:Mac").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    assert_eq!(density(), Density::Desktop);
    assert!(!app.screen().matches("label:Tabs 1").unwrap(), "the touch toolbar gives way to the Mac one");
    app.press("label:Close Settings").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();
    app.wait_for("label:New Tab").unwrap();
    app.wait_for("label:Close Tab").unwrap();
    app.wait_for("label:Back").unwrap();
    app.wait_for("label:Search or enter address").unwrap();
    assert!(!app.screen().matches("id:address").unwrap(), "the Mac toolbar mounts no second address input");
    app.press("label:/^Profile /").unwrap();
    app.press("label:Settings…").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.back().unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();
    assert!(!app.screen().shows("Find in Page"), "Back from Settings returns to the page, not the touch Menu");
    app.press_key("mod+,").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();

    app.press("label:/^Profile /").unwrap();
    app.press("label:Settings…").unwrap();
    app.wait_for("label:Touch").unwrap();
    app.press("label:Touch").unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    assert_eq!(density(), Density::Touch);
    assert!(!app.screen().matches("label:Close Settings").unwrap());
    app.wait_for("label:Mac").unwrap();
    app.press("Done").unwrap();
    app.wait_for_gone("label:Mac", WAIT).unwrap();

    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Mac").unwrap();
    app.press("label:Mac").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.set_viewport(Size::new(Points(430.), Points(932.))).unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    assert_eq!(density(), Density::Touch, "a phone-sized window keeps the touch layout");
}
