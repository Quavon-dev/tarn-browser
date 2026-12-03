// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(windows)]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn bridge(request: &serde_json::Value) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tarn-cli-bridge")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn runs_only_an_exe_no_other_account_can_change() {
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("claude.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_tarn-cli-bridge"), &cli).unwrap();
    // The copy reads no request, prints no version and fails: the bridge started it and stopped.
    let out = bridge(&serde_json::json!({ "cli_path": cli, "prompt": "hi" }));
    assert!(stderr(&out).contains("could not read the cli version"), "{}", stderr(&out));

    let script = dir.path().join("claude.cmd");
    std::fs::write(&script, "@echo 1.0").unwrap();
    let out = bridge(&serde_json::json!({ "cli_path": script, "prompt": "hi" }));
    assert!(stderr(&out).contains(".exe"), "{}", stderr(&out));

    let out = bridge(&serde_json::json!({ "cli_path": "claude.exe", "prompt": "hi" }));
    assert!(stderr(&out).contains("absolute"), "{}", stderr(&out));

    let granted = Command::new("icacls").arg(&cli).args(["/grant", "*S-1-5-32-545:(M)"]).output().unwrap();
    assert!(granted.status.success(), "{granted:?}");
    let out = bridge(&serde_json::json!({ "cli_path": cli, "prompt": "hi" }));
    assert!(stderr(&out).contains("writable by others"), "{}", stderr(&out));
}
