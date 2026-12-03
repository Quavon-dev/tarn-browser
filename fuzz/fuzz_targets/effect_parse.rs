// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::effect_file::{EffectError, MAX_EFFECT_BYTES, parse};
use browser_core::effects::{Effect, MAX_COLORS};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(css) = std::str::from_utf8(data) else { return };
    match parse(css) {
        Ok(p) => {
            assert!(p.style.kind != Effect::None && p.style.colors().len() <= MAX_COLORS);
            assert!((0. ..=1.).contains(&p.style.intensity) && (0. ..=1.).contains(&p.style.speed));
            assert!([&p.name, &p.author, &p.version].iter().all(|t| t.chars().count() <= 64));
        }
        Err(EffectError::TooLarge) => assert!(css.len() > MAX_EFFECT_BYTES),
        Err(EffectError::NoEffect | EffectError::TooDeep) => {}
    }
});
