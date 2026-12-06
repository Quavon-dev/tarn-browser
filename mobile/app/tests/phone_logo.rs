// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex};

use nsh_core::MountItem;
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use tarn_mobile::data::Memory;
use tarn_mobile::shell::Shell;

#[test]
fn the_original_logo_pref_shows_the_original_mark() {
    let dir = tempfile::tempdir().unwrap();
    Shell::<Memory>::open(dir.path()).set_switch(browser_core::prefs::ORIGINAL_LOGO, true);
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    let marks = Arc::new(Mutex::new(Vec::new()));
    let seen = marks.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::Image { source: Some(source), .. } = item {
                let source = format!("{source:?}");
                if source.contains("brand/mark") {
                    seen.lock().unwrap().push(source.contains("mark-original"));
                }
            }
        }
    });
    app.wait_for("label:Menu").unwrap();
    app.wait_for("label:Get started").unwrap();
    if app.screen().matches("label:Skip Intro").unwrap() {
        app.press("label:Skip Intro").unwrap();
    }
    app.press("label:Get started").unwrap();
    app.wait_for("label:Skip").unwrap();
    app.press("label:Skip").unwrap();
    app.wait_for("label:Menu").unwrap();
    let marks = marks.lock().unwrap();
    assert!(!marks.is_empty() && marks.iter().all(|&original| original), "only the original mark shows: {marks:?}");
}
