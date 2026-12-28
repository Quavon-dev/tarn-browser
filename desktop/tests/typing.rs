// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is typed into a page's field arrives there: its value is read back from the page. Runs the
//! debug build in `TARN_CHROMIUM_BUNDLE`, as `tarn_extension` does, and only when asked:
//! `cargo test -p tarn-desktop --test typing -- --ignored`.

#[path = "../../crates/app/tests/common/mod.rs"]
mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const PAGE: &str = "<textarea id=field autofocus style='position:fixed;inset:0;width:100%'></textarea><script>
    setInterval(() => fetch('/?' + new URLSearchParams({ value: field.value })), 200)</script>";

#[test]
#[ignore = "opens a window and needs a bundle (TARN_CHROMIUM_BUNDLE)"]
fn what_is_typed_arrives_in_the_pages_field() {
    let Some(bundle) = std::env::var_os("TARN_CHROMIUM_BUNDLE").map(std::path::PathBuf::from) else {
        eprintln!("what_is_typed_arrives_in_the_pages_field: skipped (set TARN_CHROMIUM_BUNDLE)");
        return;
    };
    let page = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", page.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    let base = url::Url::parse(&address).unwrap();
    std::thread::spawn(move || {
        for mut stream in page.incoming().flatten() {
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let asked = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).and_then(|path| base.join(path).ok());
            if let Some((_, value)) = asked.iter().flat_map(|url| url.query_pairs()).find(|(name, _)| name == "value") {
                tx.send(value.into_owned()).ok();
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}", PAGE.len()).ok();
        }
    });
    let data = common::data_dir();
    {
        let store = store::Store::open(data.path()).unwrap();
        store.set_setting("filter_updates", "off").unwrap();
        store.set_setting("app_links_mini_window", "off").unwrap();
    }
    let out = tempfile::tempdir().unwrap();
    let edit = |t: f64, name: &str| serde_json::json!({"t": t, "type": "key", "name": name, "cmd": true});
    let script = serde_json::json!([
        {"t": 8, "type": "click", "x": 600, "y": 400},
        {"t": 9, "type": "type", "text": "abc äöüßé"},
        {"t": 11, "type": "key", "name": "Backspace"},
        edit(12.5, "a"), edit(13.0, "x"), edit(14.5, "v"), edit(16.0, "v"),
    ]);
    std::fs::write(out.path().join("script.json"), script.to_string()).unwrap();
    let mut app = Command::new(bundle.join("Contents/MacOS/tarn"))
        .args(["--realtime", "--fps", "10", "--frames", "200", "--every", "200", "--out"])
        .arg(out.path())
        .arg("--script")
        .arg(out.path().join("script.json"))
        .arg(&address)
        .env("TARN_DATA_DIR", data.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(60);
    let mut seen = vec![];
    let missing = ["abc äöüßé", "abc äöüß", "", "abc äöüß", "abc äöüßabc äöüß"].into_iter().find(|want| {
        !std::iter::from_fn(|| rx.recv_timeout(until.saturating_duration_since(Instant::now())).ok()).any(|value| {
            let found = value == *want;
            seen.push(value);
            found
        })
    });
    app.kill().ok();
    app.wait().ok();
    seen.dedup();
    assert_eq!(missing, None, "the field held {seen:?}");
}
