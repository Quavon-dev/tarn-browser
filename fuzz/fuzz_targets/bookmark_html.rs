// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::bookmark_html::parse;
use import::{Bookmark, MAX_DEPTH, MAX_ITEMS, web_url};
use libfuzzer_sys::fuzz_target;

fn check(items: &[Bookmark], depth: usize) -> usize {
    assert!(depth <= MAX_DEPTH || items.iter().all(|i| matches!(i, Bookmark::Url { .. })));
    items
        .iter()
        .map(|item| match item {
            Bookmark::Url { title, url } => {
                assert!(web_url(url) && title.chars().count() <= 1024);
                1
            }
            Bookmark::Folder { title, children } => {
                assert!(title.chars().count() <= 1024);
                1 + check(children, depth + 1)
            }
        })
        .sum()
}

fuzz_target!(|data: &[u8]| {
    assert!(check(&parse(data).items, 0) <= MAX_ITEMS);
});
