// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs the extension shim against a fake bridge in Node's `vm` sandbox. Skips, with a line on
//! stderr, where Node is not installed; any other failure to run it fails the test.

use std::process::Command;

use serde_json::json;

#[test]
fn shim_answers_calls_and_fires_events() {
    match Command::new("node").arg("--version").output() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: node is not installed");
            return;
        }
        Err(e) => panic!("node could not be run: {e}"),
        Ok(_) => {}
    }
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("shim.js");
    let config = json!({"id": "abc", "base": "tarn-extension://abc/", "manifest": "{}", "messages": {}, "locale": "en", "storage": true, "alarms": true, "scripting": true, "contextMenus": true, "apis": ["webNavigation", "notifications", "sidePanel", "cookies", "downloads", "identity"], "page": true});
    std::fs::write(&script, engine::tarn_ext::bootstrap(&config)).unwrap();
    let output = Command::new("node").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tarn_ext_shim_check.mjs")).arg(&script).output().expect("node");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.trim_end().ends_with("ALL OK"), "{stdout}{}", String::from_utf8_lossy(&output.stderr));
}
