// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn an_empty_data_dir_stops_the_start_and_writes_nothing() {
    let here = tempfile::tempdir().unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_tarn-desktop")).current_dir(here.path()).env("TARN_DATA_DIR", "").stderr(Stdio::piped()).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match app.try_wait().unwrap() {
            Some(status) => break Some(status),
            None if Instant::now() > until => break None,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    app.kill().ok();
    let said = String::from_utf8(app.wait_with_output().unwrap().stderr).unwrap();
    assert_eq!(status.and_then(|s| s.code()), Some(2), "{said}");
    assert!(said.lines().count() == 1 && said.contains("TARN_DATA_DIR"), "{said}");
    assert_eq!(std::fs::read_dir(here.path()).unwrap().count(), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn compiling_a_newer_list_keeps_the_older_one_and_does_not_start_over() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let compile = |key: &str| {
        let mut app = Command::new(env!("CARGO_BIN_EXE_tarn-desktop"))
            .args(["--compile-rule-lists", "ads", key])
            .env("TARN_DATA_DIR", dir.path())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let rule = br#"[{"trigger":{"url-filter":"ads"},"action":{"type":"block"}}]"#;
        app.stdin.take().unwrap().write_all(rule).unwrap();
        assert!(app.wait().unwrap().success());
        let files = std::fs::read_dir(dir.path().join("ContentRuleLists")).unwrap().flatten();
        files.map(|f| (f.file_name(), f.metadata().unwrap().modified().unwrap())).collect::<std::collections::BTreeMap<_, _>>()
    };
    let old = compile("old");
    assert_eq!(old.len(), 1);
    let both = compile("new");
    assert_eq!(both.len(), 2, "the installed bundle still needs its list");
    assert_eq!(compile("new"), both, "what is compiled is not compiled again");
}
