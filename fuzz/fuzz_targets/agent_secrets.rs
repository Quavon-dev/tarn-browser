// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::agent::secrets::Vault;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let mut vault = Vault::default();
    let hidden = vault.redact(text, "a.test").replace("[secret", "\u{0}");
    for id in 1.. {
        let Some((value, _)) = vault.value(id) else { break };
        assert!(value.len() < 6 || !hidden.contains(value), "a kept secret is never shown");
    }
});
