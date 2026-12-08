// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::calendar::ical::{WallClock, events, with_series};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let objects: Vec<String> = text.split("\0").map(str::to_owned).collect();
    let objects = with_series(objects, |uid| text.split("\0").find(|o| o.contains(uid)).map(str::to_owned));
    let from = 20_430 * 86_400;
    let wall = |w: &WallClock| Some((w.year * 400 + i64::from(w.month * 31 + w.day)) * 86_400 + i64::from(w.hour * 3600 + w.minute * 60 + w.second));
    for event in events(&objects, (from, from + 86_400), wall, |_| 3600) {
        assert!(event.end > event.start && event.end > from && event.start < from + 86_400);
    }
});
