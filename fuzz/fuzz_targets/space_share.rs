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
    if let Ok(spaces) = read(data) {
        assert!(!spaces.is_empty() && spaces.len() <= 100);
        let total: usize = spaces.iter().map(|s| s.counts().0 + s.counts().1).sum();
        assert!(total <= 2_000);
        spaces.iter().for_each(|s| check(&s.items));
    }
});
