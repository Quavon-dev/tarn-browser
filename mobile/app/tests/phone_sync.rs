// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::sync::{self, FsDir};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, WAIT};

#[test]
fn the_sync_pane_shows_a_synced_profile_turns_off_and_asks_for_a_folder() {
    let (dir, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = store::Store::open(dir.path()).unwrap();
    store.create_first_profile("Personal", &uuid::Uuid::new_v4().to_string(), "Home", &browser_core::onboarding::FRESH).unwrap();
    browser_core::onboarding::finish(&store).unwrap();
    let profile = store.profiles().unwrap()[0].id;
    let key = sync::new_key("correct horse battery").unwrap();
    sync::enable(&store, &FsDir(shared.path().into()), profile, &shared.path().to_string_lossy(), &key).unwrap();
    drop(store);
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:Menu").unwrap();
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.type_text("label:Search settings", "passphrase").unwrap();
    app.wait_for("label:Sync").unwrap();
    app.press("label:Sync").unwrap();
    app.wait_for("Syncing Personal").unwrap();
    app.wait_for("The sync key is missing from this device. Turn sync off and join again.").expect("this build keeps no key, so it cannot sync");
    assert!(app.screen().shows("Last synced just now"));
    assert!(app.screen().shows(sync::ABOUT));

    app.press("label:Turn Off").unwrap();
    app.wait_for("label:Choose Folder…").unwrap();
    assert!(app.screen().shows("No folder chosen"));
    app.press("label:Start New").unwrap();
    app.wait_for("Choose a folder first.").unwrap();
    app.wait_for_gone("Syncing Personal", WAIT).unwrap();
    assert!(std::fs::read_dir(shared.path()).unwrap().count() == 1, "Turn Off leaves this device's file in the folder");
}
