// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::backdrop::{self, Input, MAX_COLORS, MAX_LAYERS, MAX_PRIMS, Rect};
use browser_core::backdrop_file::{BackdropError, MAX_BACKDROP_BYTES, parse};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(css) = std::str::from_utf8(data) else { return };
    match parse(css) {
        Ok(p) => {
            assert!(p.scene.layers.len() <= MAX_LAYERS && p.scene.layers.iter().all(|l| l.colors.len() <= MAX_COLORS));
            assert!([&p.name, &p.author, &p.version].iter().all(|t| t.chars().count() <= 64));
            let input = Input { pointer: Some((300., 200.)), click: Some(((310., 210.), 0.3)) };
            let prims = backdrop::frame(&p.scene, (640., 400.), Rect::new(170., 150., 300., 80.), 2.5, &input);
            assert!(prims.len() <= MAX_PRIMS + 1);
        }
        Err(BackdropError::TooLarge) => assert!(css.len() > MAX_BACKDROP_BYTES),
        Err(BackdropError::NoBackdrop | BackdropError::TooManyLayers) => {}
    }
});
