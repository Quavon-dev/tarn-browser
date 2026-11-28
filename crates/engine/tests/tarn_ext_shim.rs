//! Runs the extension shim against a fake bridge in Node's `vm` sandbox. Skips, with a line on
//! stderr, where Node is not installed.

use std::process::Command;

use serde_json::json;

#[test]
fn shim_answers_calls_and_fires_events() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: node is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("shim.js");
    let config =
        json!({"id": "abc", "base": "tarn-extension://abc/", "manifest": "{}", "messages": {}, "locale": "en", "storage": true, "alarms": true, "page": true});
    std::fs::write(&script, engine::tarn_ext::bootstrap(&config)).unwrap();
    let output = Command::new("node").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tarn_ext_shim_check.mjs")).arg(&script).output().expect("node");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.trim_end().ends_with("ALL OK"), "{stdout}{}", String::from_utf8_lossy(&output.stderr));
}
