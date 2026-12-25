// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::geometry::{Points, Size, point, px};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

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

fn tab_list(app: &mut Headless, tabs: &str, card: &str) {
    app.press(&format!("label:{tabs}")).unwrap();
    app.wait_for(&format!("label:{card}")).unwrap();
    app.long_press(&format!("label:{card}")).unwrap();
}

#[test]
fn the_phone_shell_opens_tabs_spaces_and_settings() {
    let dir = tempfile::tempdir().unwrap();
    store::Store::open(dir.path()).unwrap().set_setting(browser_core::prefs::NEW_TAB_START_PAGE.key, "off").unwrap();
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Tap to skip").unwrap();
    app.back().unwrap();
    app.wait_for_gone("Tap to skip", WAIT).expect("Back during the intro ends the intro");
    app.wait_for("label:Get started").expect("and leaves setup open");
    assert!(app.press("label:Menu").is_err(), "the tour covers the whole screen, bars included");
    app.press("label:Get started").unwrap();
    app.wait_for("label:Skip").unwrap();
    app.press("label:5 of 5").unwrap();
    app.press("label:Set up every detail ›").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    app.back().unwrap();
    app.wait_for("label:Close Setup").expect("leaving setup keeps it pending, and the start page shows it again");
    app.press("label:Close Setup").unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    assert!(!app.screen().enabled("label:Back").unwrap(), "a new tab has nothing to go back to");
    assert!(!app.screen().enabled("label:Forward").unwrap());
    app.press("label:Menu").unwrap();
    app.wait_for_gone("label:Find in Page", WAIT).unwrap();

    app.press("label:Search or enter an address").unwrap();
    app.type_text("id:address", "view-source:https://a.test").unwrap();
    app.submit("id:address").unwrap();
    assert!(app.screen().matches("label:Cancel").unwrap(), "an address Tarn cannot open keeps the field open");
    app.clear("id:address").unwrap();
    app.type_text("id:address", "6 * 7").unwrap();
    app.wait_for("= 42").unwrap();
    app.submit("id:address").unwrap();
    app.wait_for("label:Address: duckduckgo.com").unwrap();
    assert!(!app.screen().shows("Copied"), "Enter searches for what was typed; only a picked answer row copies");
    app.press("label:Address: duckduckgo.com").unwrap();
    app.clear("id:address").unwrap();
    app.type_text("id:address", "example.com").unwrap();
    app.submit("id:address").unwrap();
    app.wait_for_gone("label:Cancel", WAIT).unwrap();
    app.press("label:New Tab").unwrap();
    app.wait_for("label:Cancel").unwrap();
    assert!(!app.screen().matches("label:Tabs 1").unwrap(), "the bar's buttons step aside while the field is open");
    app.wait_for("Quick actions").unwrap();
    assert!(app.screen().matches("label:Show History").unwrap(), "the empty field lists its sections");
    app.press("label:Actions for Show History").unwrap();
    app.wait_for("label:Run").unwrap();
    assert!(!app.screen().shows("Quick actions"), "the actions page replaces the list");
    app.press("label:Back to List").unwrap();
    app.wait_for("Quick actions").unwrap();
    app.press("label:Cancel").unwrap();
    app.wait_for_gone("label:Cancel", WAIT).unwrap();
    assert!(app.screen().matches("label:Tabs 1").unwrap(), "Cancel creates no tab");
    app.press("label:Menu").unwrap();
    app.wait_for("label:History").unwrap();
    app.press("label:History").unwrap();
    app.wait_for("label:Back to Menu").unwrap();
    assert!(app.screen().shows("No history yet"), "a typed address is history only once a page commits");
    assert!(app.screen().matches("label:Address: example.com").unwrap(), "the typed address is the tab's");
    assert_eq!(app.screen().count("text:example.com"), Ok(1), "only the bar names it; History lists nothing");
    app.press("Done").unwrap();

    app.press("label:Menu").unwrap();
    app.wait_for("label:History").unwrap();
    app.press("label:History").unwrap();
    app.wait_for("label:Back to Menu").unwrap();
    app.press("label:Back to Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    assert!(!app.screen().shows("Reopen Closed Tab"), "the menu leaves out what has nothing to act on");
    app.press("label:History").unwrap();
    app.back().unwrap();
    app.wait_for("label:Find in Page").unwrap();
    app.back().unwrap();
    app.wait_for_gone("Find in Page", WAIT).expect("Back closes the Menu sheet");
    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for_gone("Find in Page", WAIT).expect("the Menu button closes its own sheet");

    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    app.press("label:Find in Page").unwrap();
    app.wait_for("label:Next").unwrap();
    app.press_key("escape").unwrap();
    assert!(!app.screen().shows("label:Next"), "Esc closes the find bar");

    app.press("label:Menu").unwrap();
    app.wait_for("label:Find in Page").unwrap();
    app.press("label:More").unwrap();
    app.press("New Tab >> nth=0").unwrap();
    app.wait_for("label:Cancel").unwrap();
    app.type_text("id:address", "example.org").unwrap();
    app.submit("id:address").unwrap();
    app.wait_for("label:Tabs 2").unwrap();
    assert!(!app.screen().matches("label:Tabs 3").unwrap(), "opening an address from New Tab adds exactly one tab");
    tab_list(&mut app, "Tabs 2", "example.org");
    app.wait_for("label:Close Tab").unwrap();
    assert!(app.screen().shows("Clean Up"), "the phone Tabs sheet sorts two loose tabs");
    assert!(!app.screen().shows("Group with Assistant"), "Group with Assistant waits for AI in Settings");
    assert!(app.screen().shows("Close All Tabs"), "the phone Tabs sheet closes all unpinned tabs");
    app.on_dialog(|d| match d.buttons.iter().find(|b| b.text == "Rename") {
        Some(b) => nsh_testing::DialogAnswer::Press(b.text.clone()),
        None => nsh_testing::default_answer(d).unwrap(),
    });
    app.press("label:Tab Actions >> nth=1").unwrap();
    app.wait_for("label:Tab name").expect("Rename in a card's actions opens a field for the name");
    app.clear("label:Tab name").unwrap();
    app.type_text("label:Tab name", "Mail").unwrap();
    app.submit("label:Tab name").unwrap();
    app.wait_for_gone("label:Tab name", WAIT).expect("Return saves the name");
    assert!(app.screen().shows("Mail"), "the card shows the new name");
    app.press("label:Close Tab >> nth=1").unwrap();
    app.press("label:Back to Page").unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("Reopen Closed Tab").unwrap();
    app.press("Reopen Closed Tab").unwrap();
    app.wait_for("label:Tabs 2").unwrap();

    for address in ["https://gitlab.com/b", "https://github.com/a"] {
        app.press("label:Menu").unwrap();
        app.wait_for("label:Find in Page").unwrap();
        app.press("label:More").unwrap();
        app.press("New Tab >> nth=0").unwrap();
        app.wait_for("label:Cancel").unwrap();
        app.type_text("id:address", address).unwrap();
        app.submit("id:address").unwrap();
    }
    tab_list(&mut app, "Tabs 4", "github.com");
    app.wait_for("label:Clean Up").unwrap();
    app.press("label:Clean Up").unwrap();
    app.wait_for("Sorted 2 tabs into groups").unwrap();
    app.wait_for("Development").expect("the phone Tabs sheet lists the sorted group under its name");
    app.press("label:Undo Sort").unwrap();
    app.wait_for_gone("Development", WAIT).expect("Undo Sort takes the group back");
    app.press("Done").unwrap();

    app.press("label:Menu").unwrap();
    app.wait_for("Private Space").unwrap();
    app.press("Private Space").unwrap();
    app.wait_for("label:Private space: kept in memory only").unwrap();
    app.press("label:Menu").unwrap();
    app.wait_for("Close Private Space").unwrap();
    app.press("Close Private Space").unwrap();
    app.wait_for_gone("label:Private space: kept in memory only", WAIT).unwrap();

    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("Spaces and Profiles").unwrap();
    app.press("Spaces and Profiles").unwrap();
    app.wait_for("New Space").unwrap();
    app.press("New Space").unwrap();
    app.wait_for("id:Space Name").unwrap();
    app.type_text("id:Space Name", " Work").unwrap();
    app.scroll("Icon", Points(800.)).unwrap();
    app.press("Create Space").unwrap();
    tab_list(&mut app, "Tabs 1", "New Tab >> nth=0");
    app.wait_for("Space 2 Work").unwrap();
    app.press("Done").unwrap();

    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.wait_for("label:Strict").unwrap();
    press_in_view(&mut app, "label:Strict");
    press_in_view(&mut app, "label:Protection");
    app.wait_for("label:Clear Browsing Data…").unwrap();
    press_in_view(&mut app, "label:Blocking");
    app.wait_for("label:Ads: On").unwrap();
    press_in_view(&mut app, "label:Ads: On");
    app.wait_for("label:Ads: Off").unwrap();
    app.press("label:Done").unwrap();

    for address in ["example.com", "example.org"] {
        app.press("label:Menu").unwrap();
        app.wait_for("label:Find in Page").unwrap();
        app.press("label:More").unwrap();
        app.press("New Tab >> nth=0").unwrap();
        app.wait_for("label:Cancel").unwrap();
        app.type_text("id:address", address).unwrap();
        app.submit("id:address").unwrap();
        app.wait_for(&format!("label:Address: {address}")).unwrap();
        if address == "example.com" {
            assert!(app.screen().matches("label:Tabs 1").unwrap(), "New Tab on the space's blank tab loads the address there");
        }
    }
    app.wait_for("label:Tabs 2").unwrap();
    app.wait_for("label:Shield: Strict").unwrap();
    tab_list(&mut app, "Tabs 2", "example.org");
    app.wait_for("label:Close Tab").unwrap();
    assert!(!app.screen().shows("Open in Split View"), "a phone shows one page at a time");
    app.press("Done").unwrap();
    app.set_viewport(Size::new(Points(1024.), Points(768.))).unwrap();
    tab_list(&mut app, "Tabs 2", "example.org");
    app.wait_for("label:Open in Split View").unwrap();
    app.press("label:Open in Split View >> nth=0").unwrap();
    app.wait_for("label:Remove from Split View").unwrap();
    let divider_x = |app: &Headless| {
        let node = app.screen().layout_nodes().into_iter().find(|n| n.test_id.as_deref() == Some("column-divider"));
        node.expect("a column divider").bounds.origin.x.0
    };
    let even = divider_x(&app);
    app.drag("label:Column divider", point(px(120.), px(0.)), Default::default()).unwrap();
    let moved = divider_x(&app);
    assert!(moved > even + 60., "the divider follows the finger: {even} -> {moved}");
    app.drag("label:Column divider", point(px(0.), px(0.)), Default::default()).unwrap();
    app.drag("label:Column divider", point(px(0.), px(0.)), Default::default()).unwrap();
    assert!((divider_x(&app) - even).abs() < 1., "a double tap evens the panes out");
    let header_x = |app: &Headless| {
        let id = app.screen().press_target("label:Remove from Split View >> nth=0").unwrap().expect("a pane header");
        app.screen().layout_nodes().into_iter().find(|n| n.id == id).unwrap().bounds.origin.x.0
    };
    let before = header_x(&app);
    let across = if before < even { 600. } else { -600. };
    app.drag("label:Remove from Split View >> nth=0", point(px(across), px(200.)), Default::default()).unwrap();
    assert!((header_x(&app) - before).abs() > 200., "a header dropped on the other pane swaps the two");
    tab_list(&mut app, "Tabs 2", "example.org");
    app.wait_for("Rotate Layout").unwrap();
    app.press("Rotate Layout").unwrap();
    app.wait_for("Close Split View").unwrap();
    app.press("Close Split View").unwrap();
    app.wait_for_gone("Close Split View", WAIT).expect("a closed split leaves its tabs open");
    app.press("label:Open in Split View >> nth=0").unwrap();
    app.wait_for("label:Remove from Split View").unwrap();
    app.press("label:Close Tab >> nth=1").unwrap();
    app.wait_for("label:Tabs 1").unwrap();
    assert!(!app.screen().shows("Remove from Split View"), "a split left with one pane ends");
}
