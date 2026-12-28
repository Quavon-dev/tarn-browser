// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(target_os = "macos")]

use std::process::Command;

#[test]
fn an_older_answer_replaces_nothing_newer() {
    let check = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("parts");
    let built = Command::new("xcrun").args(["swiftc", "Tarn/Core/Parts.swift", "tests/parts/main.swift", "-o"]).arg(&check).status();
    assert!(built.is_ok_and(|s| s.success()));
    assert!(Command::new(check).status().is_ok_and(|s| s.success()));
}
