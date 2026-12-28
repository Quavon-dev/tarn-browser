// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A page cannot open a window without the user's click. Opens a window, so it runs only when
//! asked: `cargo test -p app --test blocking -- --ignored`.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[path = "common/stores.rs"]
mod stores;

use stores::Stores;

/// The app under test: today's, or the Rune shell, whose `desktop/Cargo.toml` runs these tests too.
const APP: &str = match (option_env!("CARGO_BIN_EXE_tarn"), option_env!("CARGO_BIN_EXE_tarn-desktop")) {
    (Some(app), _) | (_, Some(app)) => app,
    _ => panic!("no app to test"),
};

fn serve(listener: TcpListener, body: String, requests: mpsc::Sender<String>) {
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (body, requests) = (body.clone(), requests.clone());
            // One thread per connection: Chromium opens sockets early and sends on them later.
            thread::spawn(move || {
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    return;
                }
                let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_owned();
                let redirect = line.split(' ').nth(1).and_then(|path| path.strip_prefix("/redirect?to=")).map(str::to_owned);
                requests.send(line).ok();
                let response = match redirect {
                    Some(to) => format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    None => format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
                };
                stream.write_all(response.as_bytes()).ok();
            });
        }
    });
}

#[test]
#[ignore = "opens a window"]
fn pages_cannot_open_windows_on_their_own() {
    let page = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let (page_port, target_port) = (page.local_addr().unwrap().port(), target.local_addr().unwrap().port());
    let (loaded, page_requests) = mpsc::channel();
    let (opened, target_requests) = mpsc::channel();
    let script = format!(
        "<script>
            setTimeout(() => window.open('http://127.0.0.1:{target_port}/timer'), 300);
            window.open('http://127.0.0.1:{target_port}/load');
            const a = document.createElement('a');
            a.href = 'http://127.0.0.1:{target_port}/synthetic-click';
            a.target = '_blank';
            document.documentElement.append(a);
            a.click();
            fetch('/done');
        </script>"
    );
    serve(page, script, loaded);
    serve(target, String::new(), opened);

    let stores = Stores::<1>::fresh();
    let data = common::data_dir();
    {
        let store = store::Store::open(data.path()).unwrap();
        store.set_setting("filter_updates", "off").unwrap();
        let profile = store.create_profile("Personal", &stores.0[0], false).unwrap();
        store.create_space(profile.id, "Home", "").unwrap();
    }
    let mut app = Command::new(APP)
        .arg(format!("http://127.0.0.1:{page_port}/"))
        .env("TARN_DATA_DIR", data.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ran = (0..2).all(|_| page_requests.recv_timeout(Duration::from_secs(15)).is_ok());
    let popup = target_requests.recv_timeout(Duration::from_secs(3)).ok();
    app.kill().ok();
    app.wait().ok();
    assert!(ran, "the page or its script never ran");
    assert_eq!(popup, None, "a window opened without a click");
}

const ADS: &str = "/ad-banner.png\n##.ad-slot\n";

/// Writes a bundle signed with `key` where `filters::load_cached` reads it: an ad and a cookie-banner
/// filter list and a malware set and rule list naming 127.0.0.1.
fn install_bundle(data: &std::path::Path, key: &ed25519_dalek::SigningKey, ads: String) {
    use ed25519_dalek::Signer;
    use shield::bundle::{FORMAT, Kind, ListEntry, MANIFEST, Manifest, SIGNATURE, sha256_hex};
    let files: [(&str, &str, Kind, Vec<u8>); 4] = [
        ("ads.txt", "ads", Kind::Filters, ads.into_bytes()),
        ("cookies.txt", "annoyances", Kind::Filters, b"/consent-banner.js\n##.cookie-notice\n".to_vec()),
        ("malware.set", "malware", Kind::Set, shield::domains::DomainSet::encode(["127.0.0.1"])),
        ("malware-rules.txt", "malware", Kind::Domains, b"127.0.0.1\n".to_vec()),
    ];
    let dir = data.join("filters/bundle");
    std::fs::create_dir_all(&dir).unwrap();
    let mut lists = Vec::new();
    for (name, category, kind, bytes) in files {
        std::fs::write(dir.join(name), &bytes).unwrap();
        lists.push(ListEntry { name: name.into(), sha256: sha256_hex(&bytes), size: bytes.len() as u64, category: category.into(), kind, count: 1 });
    }
    let manifest = serde_json::to_vec(&Manifest { format: FORMAT, version: 1, created: "2026-11-13T00:00:00Z".into(), lists }).unwrap();
    std::fs::write(dir.join(SIGNATURE), key.sign(&manifest).to_bytes()).unwrap();
    std::fs::write(dir.join(MANIFEST), manifest).unwrap();
}

/// A page that asks for listed things as soon as it is read never gets them: the first page of a
/// start waits until lists that take long to compile are attached, and so does a restored tab.
#[test]
#[ignore = "opens a window"]
fn the_first_pages_of_a_start_wait_for_the_lists() {
    first_pages(std::path::Path::new(APP), cfg!(windows));
}

/// The same for Chromium tabs, in the app `chromium_tabs_block_like_webkit` asks for.
#[test]
#[ignore = "opens a window and needs the Chromium bundle"]
fn the_first_chromium_pages_of_a_start_wait_for_the_lists() {
    first_pages(&chromium_app(), true);
}

fn chromium_app() -> std::path::PathBuf {
    std::env::var_os("TARN_TEST_CHROMIUM_APP").expect("set TARN_TEST_CHROMIUM_APP to a debug Chromium bundle's program to run this test").into()
}

fn first_pages(app: &std::path::Path, chromium: bool) {
    let page = TcpListener::bind("127.0.0.1:0").unwrap();
    let listed = TcpListener::bind("127.0.0.1:0").unwrap();
    let (page_port, listed_port) = (page.local_addr().unwrap().port(), listed.local_addr().unwrap().port());
    let ((page_tx, page_rx), (listed_tx, listed_rx)) = (mpsc::channel(), mpsc::channel());
    let body = format!(
        "<div class=\"ad-slot\">ad</div><img src=\"/ad-banner.png\"><iframe src=\"http://127.0.0.1:{listed_port}/frame\"></iframe><script>
            fetch('/cosmetic?' + getComputedStyle(document.querySelector('.ad-slot')).display);
            fetch('/engine?' + (navigator.userAgent.includes('Chrome/') ? 'chromium' : 'webkit'));
            setTimeout(() => fetch('/done'), 500);
        </script>"
    );
    serve(page, body, page_tx);
    serve(listed, String::new(), listed_tx);

    let data = common::data_dir();
    let key = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
    let many: String = (0..20_000).map(|n| format!("||ad{n}.example^\n")).collect();
    install_bundle(data.path(), &key, ADS.to_owned() + &many);
    {
        let store = store::Store::open(data.path()).unwrap();
        store.set_setting("filter_updates", "off").unwrap();
        // The address on the command line opens in a tab, which the next start restores, not in a mini window.
        store.set_setting("app_links_mini_window", "off").unwrap();
        let profile = store.create_profile("Personal", "6f1d2c3b-4a5e-4f60-8a7b-9c0d1e2f3a4c", false).unwrap();
        store.create_space(profile.id, "Home", "").unwrap();
        if chromium {
            store.set_setting("default_web_engine", "chromium").unwrap();
        }
    }
    let hex: String = key.verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let url = format!("http://localhost:{page_port}/");
    for (start, args) in [("opened", vec![url]), ("restored", Vec::new())] {
        let mut app = Command::new(app)
            .args(args)
            .env("TARN_DATA_DIR", data.path())
            .env("TARN_TEST_FILTER_KEY", &hex)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut seen = Vec::new();
        while let Ok(line) = page_rx.recv_timeout(Duration::from_secs(60)) {
            seen.push(line);
            if seen.last().is_some_and(|l| l.contains("/done")) {
                break;
            }
        }
        thread::sleep(Duration::from_secs(1));
        app.kill().ok();
        app.wait().ok();
        let listed: Vec<String> = listed_rx.try_iter().collect();
        assert!(seen.iter().any(|l| l.contains("/done")), "{start}: the page never finished: {seen:?}");
        let engine = if chromium { "/engine?chromium" } else { "/engine?webkit" };
        assert!(seen.iter().any(|l| l.contains(engine)), "{start}: not the engine under test: {seen:?}");
        assert!(!seen.iter().any(|l| l.contains("/ad-banner.png")), "{start}: the ad was requested: {seen:?}");
        assert!(seen.iter().any(|l| l.contains("/cosmetic?none")), "{start}: the ad slot was not hidden: {seen:?}");
        assert!(listed.is_empty(), "{start}: the listed host was reached: {listed:?}");
    }
}

/// Requests each server saw while the app ran: the page on `localhost` and the listed host on 127.0.0.1.
/// With `chromium`, the bundled app at that path runs the page in a Chromium tab; with `separate`,
/// the page's space keeps its website data in a store of its own.
fn run_listed(paused: bool, chromium: Option<&std::path::Path>, separate: bool) -> (Vec<String>, Vec<String>) {
    let page = TcpListener::bind("127.0.0.1:0").unwrap();
    let listed = TcpListener::bind("127.0.0.1:0").unwrap();
    let (page_port, listed_port) = (page.local_addr().unwrap().port(), listed.local_addr().unwrap().port());
    let (page_tx, page_rx) = mpsc::channel();
    let (listed_tx, listed_rx) = mpsc::channel();
    // Rule lists compile after launch, so the page waits before it loads anything listed.
    let body = format!(
        "<div class=\"ad-slot\">ad</div><div class=\"cookie-notice\">cookies</div><script>
            setTimeout(() => {{
                const img = new Image();
                img.src = '/ad-banner.png';
                const pixel = new Image();
                pixel.src = 'http://127.0.0.1:{listed_port}/img';
                const frame = document.createElement('iframe');
                frame.src = 'http://127.0.0.1:{listed_port}/frame';
                const consent = document.createElement('script');
                consent.src = '/consent-banner.js';
                document.body.append(img, frame, consent);
                fetch('/cosmetic?' + getComputedStyle(document.querySelector('.ad-slot')).display);
                fetch('/engine?' + (navigator.userAgent.includes('Chrome/') ? 'chromium' : 'webkit'));
                fetch('/cookie-notice?' + getComputedStyle(document.querySelector('.cookie-notice')).display);
                setTimeout(() => {{ location = '/redirect?to=http://127.0.0.1:{listed_port}/navigate'; }}, 500);
                setTimeout(() => fetch('/done'), 1500);
            }}, 3000);
        </script>"
    );
    serve(page, body, page_tx);
    serve(listed, String::new(), listed_tx);

    let stores = Stores::fresh();
    let [own, space_store] = &stores.0;
    let data = common::data_dir();
    let key = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
    install_bundle(data.path(), &key, ADS.into());
    {
        let store = store::Store::open(data.path()).unwrap();
        store.set_setting("filter_updates", "off").unwrap();
        let profile = store.create_profile("Personal", own, false).unwrap();
        let space = store.create_space(profile.id, "Home", "").unwrap();
        if separate {
            store.set_space_store(space.id, space_store).unwrap();
        }
        store.set_site_paused(profile.id, "localhost", paused).unwrap();
        if chromium.is_some() {
            store.set_setting("default_web_engine", "chromium").unwrap();
        }
    }
    let hex: String = key.verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    // shortcut: a new Chromium profile's first start never loads its page, so the profile is started once first; drop this when that is fixed.
    if let Some(app) = chromium {
        let mut warm =
            Command::new(app).env("TARN_DATA_DIR", data.path()).env("TARN_TEST_FILTER_KEY", &hex).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        thread::sleep(Duration::from_secs(15));
        warm.kill().ok();
        warm.wait().ok();
        let _ = std::fs::remove_file(data.path().join("Chromium/SingletonLock"));
    }
    let mut app = Command::new(chromium.unwrap_or(std::path::Path::new(APP)))
        .arg(format!("http://localhost:{page_port}/"))
        .env("TARN_DATA_DIR", data.path())
        .env("TARN_TEST_FILTER_KEY", hex)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut seen = Vec::new();
    while let Ok(line) = page_rx.recv_timeout(Duration::from_secs(if chromium.is_some() { 40 } else { 20 })) {
        let done = line.contains("/done");
        seen.push(line);
        if done {
            break;
        }
    }
    thread::sleep(Duration::from_millis(500));
    app.kill().ok();
    app.wait().ok();
    (seen, listed_rx.try_iter().collect())
}

#[test]
#[ignore = "opens a window"]
fn signed_lists_block_ads_cookie_banners_and_dangerous_sites_and_a_pause_lifts_only_page_lists() {
    lists_hold(false);
}

#[test]
#[ignore = "opens a window"]
fn the_same_lists_hold_in_a_space_with_its_own_website_data() {
    lists_hold(true);
}

fn lists_hold(separate: bool) {
    let (page, listed) = run_listed(false, None, separate);
    assert!(page.iter().any(|l| l.contains("/done")), "the page never finished: {page:?}");
    assert!(!page.iter().any(|l| l.contains("/ad-banner.png")), "the ad was requested: {page:?}");
    assert!(page.iter().any(|l| l.contains("/cosmetic?none")), "the ad slot was not hidden: {page:?}");
    assert!(!page.iter().any(|l| l.contains("/consent-banner.js")), "the consent script was requested: {page:?}");
    assert!(page.iter().any(|l| l.contains("/cookie-notice?none")), "the cookie notice was not hidden: {page:?}");
    assert!(page.iter().any(|l| l.contains("/redirect?to=")), "the redirect was never requested: {page:?}");
    assert!(listed.is_empty(), "the listed host was reached: {listed:?}");

    let (page, listed) = run_listed(true, None, separate);
    assert!(page.iter().any(|l| l.contains("/done")), "the paused page never finished: {page:?}");
    assert!(page.iter().any(|l| l.contains("/ad-banner.png")), "a paused site still blocks ads: {page:?}");
    assert!(page.iter().any(|l| l.contains("/cosmetic?block")), "a paused site still hides ad slots: {page:?}");
    assert!(page.iter().any(|l| l.contains("/consent-banner.js")), "a paused site still blocks consent scripts: {page:?}");
    assert!(page.iter().any(|l| l.contains("/cookie-notice?block")), "a paused site still hides cookie notices: {page:?}");
    assert!(listed.is_empty(), "a pause let the listed host through: {listed:?}");
}

/// The same lists in a Chromium tab. Needs a debug Chromium bundle, the only kind that takes the
/// test key: `TARN_PROFILE=debug TARN_SIGN_IDENTITY=<team identity> scripts/bundle.sh`, then
/// `TARN_TEST_CHROMIUM_APP=target/debug/Tarn.app/Contents/MacOS/tarn`. Element hiding is not built for Chromium yet.
#[test]
#[ignore = "opens a window and needs the Chromium bundle"]
fn chromium_tabs_block_like_webkit() {
    let app = chromium_app();
    let (page, listed) = run_listed(false, Some(&app), false);
    assert!(page.iter().any(|l| l.contains("/done")), "the page never finished: {page:?}");
    assert!(page.iter().any(|l| l.contains("/engine?chromium")), "the page ran in another engine: {page:?}");
    assert!(!page.iter().any(|l| l.contains("/ad-banner.png")), "the ad was requested: {page:?}");
    assert!(!page.iter().any(|l| l.contains("/consent-banner.js")), "the consent script was requested: {page:?}");
    assert!(page.iter().any(|l| l.contains("/redirect?to=")), "the redirect was never requested: {page:?}");
    assert!(listed.is_empty(), "the listed host was reached: {listed:?}");

    let (page, listed) = run_listed(true, Some(&app), false);
    assert!(page.iter().any(|l| l.contains("/done")), "the paused page never finished: {page:?}");
    assert!(page.iter().any(|l| l.contains("/ad-banner.png")), "a paused site still blocks ads: {page:?}");
    assert!(page.iter().any(|l| l.contains("/consent-banner.js")), "a paused site still blocks consent scripts: {page:?}");
    assert!(listed.is_empty(), "a pause let the listed host through: {listed:?}");
}
