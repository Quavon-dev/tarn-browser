// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Bounds, Points, Size};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn bounds_of(app: &Headless, selector: &str) -> Bounds<Points> {
    let node = app.screen().press_target(selector).unwrap().unwrap();
    app.screen().layout_nodes().into_iter().find(|n| n.id == node).map(|n| n.bounds).unwrap()
}

#[test]
fn the_mac_settings_window_shows_one_pane_at_a_time() {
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
    app.wait_for("label:Touch").unwrap();
    assert!(!app.screen().shows("Search the text of visited pages"), "only the Appearance pane shows");
    app.press("label:Window and sidebar").unwrap();
    app.wait_for("label:Compact density: Off").unwrap();
    app.set_viewport(Size::new(Points(400.), Points(800.))).unwrap();
    app.wait_for("label:Match system appearance: On").unwrap();
    assert_eq!(app.screen().count("label:Compact density: Off"), Ok(0), "the pane narrowed to touch drops the Mac-only switch");
    app.set_viewport(Size::new(Points(1376.), Points(1032.))).unwrap();

    app.press("label:Browsing").unwrap();
    app.wait_for("label:Shortcuts and page text").unwrap();
    app.wait_for_gone("label:Touch", WAIT).unwrap();
    assert!(!app.screen().shows("Search the text of visited pages"), "the setting waits in its fold");
    app.press("label:Shortcuts and page text").unwrap();
    app.wait_for("Search the text of visited pages").unwrap();

    app.type_text("label:Search settings", "keys").unwrap();
    app.wait_for("label:Keyboard Shortcuts").unwrap();
    app.press("label:Keyboard Shortcuts").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();
    app.wait_for("Open location").unwrap();
    for row in ["Pin or unpin tab", "Toggle sidebar", "Select tab 1–8", "Switch to space 1–9", "Close command bar, popover or Settings"] {
        app.wait_for(row).unwrap();
    }
    assert!(app.screen().shows("⌘D") || app.screen().shows("Ctrl+D"), "rows show the shared table's keys");
    app.press_key("mod+,").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.press_key("mod+2").unwrap();
    app.wait_for("label:Shortcuts and page text").unwrap();

    app.press_key("mod+1").unwrap();
    app.wait_for("label:Change Design").unwrap();
    for part in ["label:Flip", "label:Share Card", "parameters removed", "HTTPS upgrades", "local visits blocked"] {
        app.wait_for(part).unwrap();
    }
    assert!(!app.screen().shows("Parameters removed"), "the card's numbers show once, beside the card");
    assert_eq!(
        app.screen().texts().iter().filter(|t| t.starts_with("Protected ")).count(),
        1,
        "the column beside the card says since when; the card's back has the date"
    );
    let (card, flip) = (bounds_of(&app, "label:/^Shield card of/"), bounds_of(&app, "label:Flip"));
    assert!(card.origin.x.0 + card.size.width.0 <= flip.origin.x.0, "the actions sit beside the card in a wide pane: {card:?} {flip:?}");
    let design = bounds_of(&app, "label:Change Design");
    assert!(
        (design.origin.y.0 - flip.origin.y.0).abs() < 0.5 && (design.size.width.0 - flip.size.width.0).abs() < 0.5,
        "Flip and Change Design share a row: {flip:?} {design:?}"
    );
    let numbers: Vec<_> =
        app.screen().layout_nodes().into_iter().filter(|n| n.test_id.as_deref() == Some("profile-number") && !n.hidden).map(|n| n.bounds).collect();
    assert_eq!(numbers.len(), 3);
    assert!(numbers.iter().all(|b| (b.origin.y.0 - numbers[0].origin.y.0).abs() < 0.5), "the three numbers share one row: {numbers:?}");
    let levels = bounds_of(&app, "label:Lockdown");
    let below = numbers.iter().map(|b| b.origin.y.0 + b.size.height.0).fold(0., f32::max);
    assert!(levels.origin.x.0 >= card.origin.x.0 + card.size.width.0, "the Shield level sits in the column beside the card: {card:?} {levels:?}");
    assert!(levels.origin.y.0 >= below && levels.origin.y.0 + levels.size.height.0 <= flip.origin.y.0, "under the numbers, above the actions: {levels:?}");
    assert_eq!(app.screen().texts().iter().filter(|t| **t == "Shield level").count(), 1, "no second Shield level section");
    let motto = |s: &nsh_testing::Screen| s.texts().iter().filter(|t| **t == "Trackers blocked, links cleaned").count() == 1;
    assert!(motto(app.screen()), "the level's meaning shows under it, not on the card");
    assert!(!app.screen().shows("Counted on this device only and never sent anywhere."), "the header badge already says it");
    app.press("label:Strict").unwrap();
    app.wait_until("Strict is the profile's level", WAIT, |s| s.selected("label:Strict").unwrap_or(false)).unwrap();
    app.press("label:Standard").unwrap();
    app.press("label:Last 7 days").unwrap();
    app.wait_for("Most protected sites").unwrap();
    app.wait_for("Sites show here once Shield has stopped something on them.").unwrap();
    let stats = |s: &nsh_testing::Screen, id: &str| s.layout_nodes().into_iter().find(|n| n.test_id.as_deref() == Some(id) && !n.hidden).map(|n| n.bounds);
    let (week, sites) = (stats(app.screen(), "profile-week").unwrap(), stats(app.screen(), "profile-sites").unwrap());
    assert!(
        sites.origin.x.0 >= week.origin.x.0 + week.size.width.0 && (sites.origin.y.0 - week.origin.y.0).abs() < 0.5,
        "Most protected sites sits beside Last 7 days: {week:?} {sites:?}"
    );
    app.set_viewport(Size::new(Points(834.), Points(1194.))).unwrap();
    app.wait_until("the hero stacks in a narrow pane", WAIT, |s| {
        let found = |sel: &str| s.press_target(sel).ok().flatten().and_then(|id| s.layout_nodes().into_iter().find(|n| n.id == id).map(|n| n.bounds));
        matches!((found("label:/^Shield card of/"), found("label:Flip")), (Some(c), Some(f)) if f.origin.y.0 >= c.origin.y.0 + c.size.height.0)
    })
    .unwrap();
    app.wait_until(
        "the two cards stack in a narrow pane",
        WAIT,
        |s| matches!((stats(s, "profile-week"), stats(s, "profile-sites")), (Some(w), Some(t)) if t.origin.y.0 >= w.origin.y.0 + w.size.height.0),
    )
    .unwrap();
    app.set_viewport(Size::new(Points(1376.), Points(1032.))).unwrap();

    app.press("label:Protection").unwrap();
    app.wait_for("Clear Browsing Data…").unwrap();

    app.press("label:Advanced").unwrap();
    app.wait_for("label:About Tarn").unwrap();
    app.press("label:About Tarn").unwrap();
    app.wait_for("Open-source licences").unwrap();
    app.press("Open-source licences").unwrap();
    app.wait_for("Open-Source Licences").unwrap();
    assert!(app.screen().matches("label:Close Settings").unwrap(), "licences open inside the Settings window");
    app.back().unwrap();
    app.wait_for("Open-source licences").unwrap();
    assert!(app.screen().matches("label:Close Settings").unwrap(), "Back steps from the licences to the pane, not out of Settings");
    app.press("Open-source licences").unwrap();
    app.wait_for("Open-Source Licences").unwrap();
    app.press("label:Back").unwrap();
    app.wait_for("Open-source licences").unwrap();

    app.press("label:Extensions & AI").unwrap();
    app.wait_for_gone("Open-source licences", WAIT).unwrap();
    assert!(app.screen().matches("label:Close Settings").unwrap(), "Extensions is a pane of the Settings window");

    app.press_key("escape").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();
    app.press_key("mod+,").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Touch").unwrap();
    app.press("label:Touch").unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    assert!(!app.screen().matches("label:Close Settings").unwrap(), "Touch goes back to the settings sheet");
    app.wait_for("label:Back to Settings").unwrap();
    app.press("label:Back to Settings").unwrap();
    app.wait_until("the touch Profile shows the level's meaning under it", WAIT, motto).unwrap();
    app.press("label:Browsing").unwrap();
    app.press("label:Shortcuts and page text").unwrap();
    app.wait_for("Search the text of visited pages").unwrap();
}
