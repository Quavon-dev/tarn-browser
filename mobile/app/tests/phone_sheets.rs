// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Bounds, Points};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

fn text_bounds(app: &Headless, text: &str) -> Bounds<Points> {
    let nodes = app.screen().layout_nodes();
    nodes.iter().find(|n| n.text.as_ref().is_some_and(|t| t.text.text.starts_with(text))).unwrap_or_else(|| panic!("no text {text}")).bounds
}

fn bottom_of(app: &Headless, text: &str) -> f32 {
    let at = text_bounds(app, text);
    at.origin.y.0 + at.size.height.0
}

fn shown_below(app: &Headless, text: &str, within: f32) -> usize {
    let bottom = bottom_of(app, text);
    let nodes = app.screen().layout_nodes();
    nodes
        .iter()
        .filter(|n| !n.hidden && n.bounds.size.width.0 > 0. && n.bounds.size.height.0 > 0.)
        .filter(|n| (bottom..bottom + within).contains(&n.bounds.origin.y.0))
        .count()
}

fn press_in_view(app: &mut Headless, selector: &str) {
    for _ in 0..40 {
        let screen = app.screen();
        let target = screen.press_target(selector).unwrap().unwrap();
        let nodes = screen.layout_nodes();
        let at = nodes.iter().find(|n| n.id == target).unwrap().bounds;
        let (top, bottom) = (at.origin.y.0, at.origin.y.0 + at.size.height.0);
        let port = nodes
            .iter()
            .filter(|n| n.scroll.as_ref().is_some_and(|s| !s.horizontal) && n.bounds.size.height.0 > 0. && n.bounds.origin.x.0 <= at.origin.x.0)
            .filter(|n| n.bounds.origin.x.0 + n.bounds.size.width.0 >= at.origin.x.0 + at.size.width.0)
            .map(|n| (n.bounds.origin.y.0, n.bounds.origin.y.0 + n.bounds.size.height.0))
            .next_back()
            .unwrap();
        if top >= port.0 && bottom <= port.1 {
            return app.press(selector).unwrap();
        }
        let by = if bottom > port.1 { (bottom - port.1 + 24.).min(300.) } else { -((port.0 - top + 24.).min(300.)) };
        app.scroll(selector, Points(by)).unwrap();
    }
    panic!("{selector} never came into view");
}

fn from_menu(app: &mut Headless, entry: &str) {
    app.press("label:Menu").unwrap();
    if matches!(entry, "Extensions" | "Settings") {
        app.press("label:More").unwrap();
    }
    app.wait_for(&format!("label:{entry}")).unwrap();
    press_in_view(app, &format!("label:{entry}"));
}

fn done(app: &mut Headless, gone: &str) {
    app.press("label:Done").unwrap();
    app.wait_for_gone(gone, WAIT).unwrap();
}

#[test]
fn phone_sheets_go_back_to_their_opener_and_show_what_applies() {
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
    app.wait_for("label:Share…").unwrap();
    assert!(app.screen().matches("label:Reload").unwrap() || app.screen().matches("label:Stop Loading").unwrap(), "the phone's Menu reloads");
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:Share…", WAIT).unwrap();

    from_menu(&mut app, "Extensions");
    app.wait_for("label:Back to Menu").unwrap();
    app.wait_for_gone("label:Spaces and Profiles", WAIT).expect("Extensions opens as its own sheet, not More");
    done(&mut app, "label:Back to Menu");

    from_menu(&mut app, "Settings");
    app.type_text("label:Search settings", "extensions").unwrap();
    app.wait_for("label:Extensions").unwrap();
    app.press("label:Extensions").unwrap();
    app.wait_for("label:Back to Settings").unwrap();
    assert!(!app.screen().matches("label:Search settings").unwrap(), "a search result opens its tab");
    app.wait_for("Extensions & AI").unwrap();
    app.press("label:Extensions").unwrap();
    app.wait_for_gone("Extensions & AI", WAIT).unwrap();
    app.press("label:Back to Settings").unwrap();
    app.wait_for("Extensions & AI").expect("going back returns to the tab it was opened from");
    app.press("label:Back to Settings").unwrap();
    app.wait_for("label:Search settings").unwrap();
    assert_eq!(app.screen().input_text("label:Search settings").unwrap(), Some(""), "the search ends once a result opens");
    done(&mut app, "label:Search settings");

    from_menu(&mut app, "Show QR Code");
    app.wait_for("label:Back to Menu").unwrap();
    done(&mut app, "label:Back to Menu");

    from_menu(&mut app, "Share…");
    app.wait_for("label:QR Code").unwrap();
    app.press("label:QR Code").unwrap();
    app.wait_for("label:Back to Share").unwrap();
    done(&mut app, "label:Back to Share");

    from_menu(&mut app, "Downloads");
    app.wait_for("No downloads yet").unwrap();
    assert!(!app.screen().shows("Finished"), "no Finished heading without finished downloads");
    let gap = text_bounds(&app, "No downloads yet").origin.y.0 - bottom_of(&app, "Downloads are ");
    assert!(gap < 12., "no empty card sits between the note and the empty state ({gap} pt)");
    assert_eq!(shown_below(&app, "No downloads yet", 40.), 0, "no empty Finished card under the empty state");
    done(&mut app, "No downloads yet");

    assert!(!app.screen().shows("Private"), "a normal space is not labelled private");
    from_menu(&mut app, "Private Space");
    app.wait_for("label:New Tab").unwrap();
    app.press("label:New Tab").unwrap();
    app.type_text("id:address", "example.com").unwrap();
    app.submit("id:address").unwrap();
    app.wait_for("Private").expect("the address bar says it is a private space");
    assert!(app.screen().matches("label:Shield: Private, Standard").unwrap(), "the Shield button names the private space");
}
