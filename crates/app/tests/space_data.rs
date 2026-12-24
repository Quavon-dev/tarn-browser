// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A space that keeps its own website data: its cookies reach neither another space nor the
//! profile, and certificates are judged in it as everywhere (`blocking.rs` has its lists). Opens
//! windows, so it runs only when asked: `cargo test -p app --test space_data -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, Stream};
use store::{Id, SavedWindow, Store};

const PROFILE: &str = "5d0a1c7e-3b42-4f19-9c55-7a1e2d3c4b01";
const A: &str = "5d0a1c7e-3b42-4f19-9c55-7a1e2d3c4b0a";
const B: &str = "5d0a1c7e-3b42-4f19-9c55-7a1e2d3c4b0b";

/// Answers page requests and reports each; only the first answer sets the cookie, since restored
/// tabs load again in later launches. With `tls`, over TLS.
fn serve(listener: TcpListener, tls: Option<Arc<ServerConfig>>) -> mpsc::Receiver<String> {
    let (tx, requests) = mpsc::channel();
    thread::spawn(move || {
        let mut cookie = "Set-Cookie: tarn=1; Max-Age=3600; Path=/\r\n";
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
            let mut answer = |stream: &mut dyn ReadWrite| {
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let page = request.starts_with("GET /?visit=");
                let response =
                    format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n", if page { cookie } else { "" });
                stream.write_all(response.as_bytes()).ok();
                if page {
                    cookie = "";
                    tx.send(request).ok();
                }
            };
            match &tls {
                Some(config) => answer(&mut Stream::new(&mut ServerConnection::new(config.clone()).unwrap(), &mut stream)),
                None => answer(&mut stream),
            }
        }
    });
    requests
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

/// Opens `url` in `space` and returns the page request, if one came.
fn visit(data: &Path, space: Id, url: &str, requests: &mpsc::Receiver<String>, tag: u32) -> Option<String> {
    let store = Store::open(data).unwrap();
    store.windows().unwrap().iter().for_each(|w| store.delete_window(w.id).unwrap());
    store.create_window(&SavedWindow { width: 900., height: 700., space_id: Some(space), ..Default::default() }).unwrap();
    drop(store);
    let mut app = Command::new(env!("CARGO_BIN_EXE_tarn"))
        .arg(format!("{url}/?visit={tag}"))
        .env("TARN_DATA_DIR", data)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let request = std::iter::from_fn(|| requests.recv_timeout(Duration::from_secs(15)).ok()).find(|r| r.starts_with(&format!("GET /?visit={tag} ")));
    thread::sleep(Duration::from_secs(3));
    Command::new("kill").arg(app.id().to_string()).status().ok();
    thread::sleep(Duration::from_secs(2));
    app.kill().ok();
    app.wait().ok();
    request
}

/// A profile with an unmarked space and the marked spaces A and B.
fn profile() -> (tempfile::TempDir, Id, [Id; 3]) {
    let data = tempfile::tempdir().unwrap();
    let store = Store::open(data.path()).unwrap();
    store.set_setting("filter_updates", "off").unwrap();
    let profile = store.create_profile("Personal", PROFILE, false).unwrap();
    let spaces = [("Home", None), ("A", Some(A)), ("B", Some(B))].map(|(name, own)| {
        let id = store.create_space(profile.id, name, "").unwrap().id;
        own.into_iter().for_each(|uuid| store.set_space_store(id, uuid).unwrap());
        id
    });
    (data, profile.id, spaces)
}

#[test]
#[ignore = "opens windows"]
fn a_cookie_stays_in_the_space_that_got_it() {
    let (data, _, [home, a, b]) = profile();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let requests = serve(listener, None);
    let has_cookie = |space, tag| visit(data.path(), space, &url, &requests, tag).expect("page never requested").contains("tarn=1");
    assert!(!has_cookie(a, 1));
    assert!(!has_cookie(b, 2), "another space of the profile got the cookie");
    assert!(!has_cookie(home, 3), "the profile's store got the cookie");
    assert!(has_cookie(a, 4), "the space did not keep its own cookie");
}

#[test]
#[ignore = "opens windows"]
fn an_untrusted_certificate_is_refused_until_the_profile_trusts_it() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let openssl = |args: &[&str]| assert!(Command::new("openssl").args(args).current_dir(dir.path()).stderr(Stdio::null()).status().unwrap().success());
    openssl(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30", "-subj", "/CN=localhost", "-keyout", "key.pem", "-out", "cert.pem"]);
    openssl(&["x509", "-in", "cert.pem", "-outform", "der", "-out", "cert.der"]);
    openssl(&["pkcs8", "-topk8", "-nocrypt", "-in", "key.pem", "-outform", "der", "-out", "key.der"]);
    let [cert, key] = ["cert.der", "key.der"].map(|f| std::fs::read(dir.path().join(f)).unwrap());
    let fingerprint: String = sha2::Sha256::digest(&cert).iter().map(|b| format!("{b:02x}")).collect();
    let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert)], PrivatePkcs8KeyDer::from(key).into())
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (data, profile, [_, a, _]) = profile();
    let (url, requests) = (format!("https://localhost:{port}"), serve(listener, Some(Arc::new(config))));
    assert_eq!(visit(data.path(), a, &url, &requests, 1), None, "a page behind an untrusted certificate loaded");
    Store::open(data.path()).unwrap().set_cert_exception(profile, "localhost", port, &fingerprint).unwrap();
    assert!(visit(data.path(), a, &url, &requests, 2).is_some(), "the profile's exception does not hold in the space");
}
