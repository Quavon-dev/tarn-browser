// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::import::Bookmark;
use browser_core::space_share::read;
use engine::nav_policy::{Decision, Source, decide};
use libfuzzer_sys::fuzz_target;

fn check(items: &[Bookmark]) {
    for item in items {
        match item {
            Bookmark::Url { url, .. } => assert_eq!(decide(&url::Url::parse(url).unwrap(), Source::Sync), Decision::Allow),
            Bookmark::Folder { children, .. } => check(children),
        }
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(shared) = read(data) {
        let (tabs, folders) = shared.counts();
        assert!(tabs + folders <= 2_000);
        check(&shared.items);
    }
});
