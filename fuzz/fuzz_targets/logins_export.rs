// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use engine::logins::{MAX_PASSWORD, account, export, origin};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(site) = origin(&String::from_utf8_lossy(data)) {
        assert_eq!(origin(&site).as_ref(), Some(&site));
    }
    let Ok(export) = export(data) else { return };
    for (key, password) in export.logins {
        let (site, username) = key.split_once(' ').expect("an origin, a space and a username");
        assert_eq!(account(site, username).as_ref(), Some(&key));
        assert!((1..=MAX_PASSWORD).contains(&password.len()));
    }
});
