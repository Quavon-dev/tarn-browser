// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use browser_core::ext_package::{remove_tree, unpack};
use libfuzzer_sys::fuzz_target;

fn dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| std::env::temp_dir().join(format!("tarn-fuzz-ext-package-{}", std::process::id())))
}

fuzz_target!(|data: &[u8]| {
    let dest = dir().join("out");
    let _ = unpack(data, &dest, data.first().is_some_and(|b| b & 1 == 1));
    let _ = remove_tree(&dest);
});
