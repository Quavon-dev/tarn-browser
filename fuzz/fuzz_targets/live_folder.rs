// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::live_folder::{MAX_ITEMS, Source};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = Source::parse(&text);
    for source in ["https://a.test/feed", "https://github.com/o/r/pulls", "https://gitlab.com/g/s/p/-/merge_requests"] {
        let items = Source::parse(source).unwrap().refresh_from(&text);
        assert!(items.len() <= MAX_ITEMS);
        for item in items {
            assert!(item.url.starts_with("http://") || item.url.starts_with("https://"));
            assert!(!item.title.chars().any(|c| c.is_control() || store::is_invisible(c)));
        }
    }
});
