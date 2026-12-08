// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use import::{Browser, Source};
use libfuzzer_sys::fuzz_target;

fn dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("tarn-fuzz-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary directory");
        dir
    })
}

fuzz_target!(|data: &[u8]| {
    let Some((&which, rest)) = data.split_first() else { return };
    let (browser, file) = match which % 7 {
        0 => (Browser::Chrome, "Bookmarks"),
        1 => (Browser::Chrome, "History"),
        2 => (Browser::Firefox, "places.sqlite"),
        3 => (Browser::Firefox, "places.sqlite"),
        4 => (Browser::Firefox, "cookies.sqlite"),
        5 => (Browser::Arc, "StorableSidebar.json"),
        _ => (Browser::Arc, "StorableLinkRouting.json"),
    };
    let dir = dir();
    let path = dir.join(file);
    std::fs::write(&path, rest).expect("the source file is written");
    let sidebar = dir.join("StorableSidebar.json");
    if which % 7 == 6 {
        std::fs::write(&sidebar, ROUTED_SIDEBAR).expect("the sidebar is written");
    }
    // Arc keeps its sidebar two folders above the profile.
    let profile = dir.join("User Data/Default");
    let source = Source { browser, label: String::new(), dir: if browser == Browser::Arc { profile } else { dir.clone() } };
    match which % 7 {
        0 | 3 => {
            let _ = source.bookmarks();
        }
        1 | 2 => {
            let _ = source.history();
        }
        4 => {
            let _ = source.cookies();
        }
        _ => {
            let _ = source.sidebar();
        }
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&sidebar);
});

const ROUTED_SIDEBAR: &str = r#"{"sidebar":{"containers":[{"spaces":[{"id":"s","newContainerIDs":[{"pinned":{}},"p"]}],"items":[]}]}}"#;
