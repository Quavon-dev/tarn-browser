// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::display_tests::on_display_thread;
use super::*;
use crate::extensions::Note;
use crate::extensions::tests::{Fixture, fixture, fixture_with, set_profile_level, set_site_level};
use store::Id;

const PAGE: &str = "<!doctype html><html><body><div id=\"marker\">m</div><script src=\"/blocked.js\"></script><script src=\"/ok.js\"></script></body></html>";
const FRAME: &str = "<!doctype html><body>frame<script>setInterval(() => { const d = document.documentElement.dataset; \
    parent.postMessage([d.tarnFrame, d.tarnFrameReply].join('|'), '*'); }, 100);</script></body>";
const WORLD: &str = "tarn-ext-fixture01";
const UNSENT: &str = "localhost|error: The message could not be sent.";

fn spin_until(done: impl Fn() -> bool, secs: u64) -> bool {
    let context = glib::MainContext::default();
    let end = Instant::now() + Duration::from_secs(secs);
    while !done() && Instant::now() < end {
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(10));
    }
    done()
}

struct Server {
    url: String,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn hit(&self, path: &str) -> bool {
        self.hits.lock().unwrap().iter().any(|p| p == path)
    }
}

fn server() -> Server {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap_or(0);
            let line = String::from_utf8_lossy(&request[..n]).lines().next().unwrap_or_default().to_owned();
            let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
            seen.lock().unwrap().push(path.clone());
            if path == "/stream" || path == "/socket" {
                let (ended, request) = (seen.clone(), String::from_utf8_lossy(&request[..n]).into_owned());
                std::thread::spawn(move || {
                    let key = request.lines().find_map(|l| l.strip_prefix("Sec-WebSocket-Key: "));
                    let (head, part) = match key {
                        Some(key) => {
                            let mut sum = glib::Checksum::new(glib::ChecksumType::Sha1).unwrap();
                            sum.update(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes());
                            let accept = glib::base64_encode(&sum.digest());
                            (
                                format!("101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}"),
                                vec![0x81, 1, b'.'],
                            )
                        }
                        None => ("200 OK\r\nContent-Type: text/plain\r\nConnection: close".to_owned(), vec![b'.'; 4096]),
                    };
                    let _ = stream.write_all(format!("HTTP/1.1 {head}\r\n\r\n").as_bytes());
                    while stream.write_all(&part).is_ok() {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    ended.lock().unwrap().push(format!("{path} ended"));
                });
                continue;
            }
            if let Some(to) = path.strip_prefix("/hop?") {
                let _ = stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                continue;
            }
            let (kind, body) = match path.split('?').next().unwrap_or_default() {
                "/blocked.js" => ("text/javascript", "window.blockedRan = 1;".to_owned()),
                "/ok.js" => ("text/javascript", "window.okRan = 1;".to_owned()),
                "/framed" => (
                    "text/html",
                    format!(
                        "<!doctype html><body><script>window.report = 'none'; addEventListener('message', e => {{ window.report = String(e.data); }});</script>\
                         <iframe src=\"http://localhost:{port}/frame\"></iframe></body>"
                    ),
                ),
                "/frame" => ("text/html", FRAME.to_owned()),
                _ => ("text/html", PAGE.to_owned()),
            };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes()));
        }
    });
    Server { url: format!("http://127.0.0.1:{port}/"), hits }
}

fn eval(web: &WebView, script: &str, world: Option<&str>) -> String {
    let out = Rc::new(RefCell::new(None));
    let slot = out.clone();
    web.call_async_javascript_function(script, None, world, None, None::<&webkit6::gio::Cancellable>, move |r| {
        *slot.borrow_mut() = Some(r.map(|v| v.to_str().to_string()).unwrap_or_else(|e| format!("error {e}")));
    });
    assert!(spin_until(|| out.borrow().is_some(), 20), "the page answered {script}");
    out.take().unwrap_or_default()
}

fn forward(state: &State, f: &Fixture) {
    let messages: Vec<JsonValue> = {
        let mut events = state.events.borrow_mut();
        let (ext, rest): (Vec<_>, Vec<_>) = events.drain(..).partition(|(n, _)| n == "extensionMessage");
        *events = rest;
        ext.into_iter().map(|(_, d)| d).collect()
    };
    for m in messages {
        crate::extensions::message(f.profile, f.tab, m["world"].as_str().unwrap(), m["json"].as_str().unwrap());
    }
}

/// Runs the shell's side of the bridge on this thread too, as the single-thread tests need.
fn bridge() {
    use futures_util::StreamExt;
    let mut events = crate::extensions::connect();
    glib::MainContext::default().spawn_local(async move {
        while let Some(event) = events.next().await {
            crate::extensions::on_event(event);
        }
    });
}

fn tab_view(f: &Fixture, profile: &str, level: ShieldLevel) -> Rc<State> {
    view_with(f, profile, level, false)
}

fn view_with(f: &Fixture, profile: &str, level: ShieldLevel, no_extensions: bool) -> Rc<State> {
    let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), no_extensions: Cell::new(no_extensions), ..State::default() });
    state.level.set(level);
    *state.levels.borrow_mut() = Levels::parse(&json!({}), level);
    *state.profile.borrow_mut() = profile.to_owned();
    *state.tab.borrow_mut() = format!("false-{}", f.tab);
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let wanted = Build { key: StoreKey::parse(profile).unwrap(), level, lists: Vec::new() };
    *state.built.borrow_mut() = Some(wanted.clone());
    build(&state, &wanted, &[], None);
    state
}

fn persistent_view(f: &Fixture) -> Rc<State> {
    tab_view(f, &f.core.disk.profile(f.profile).unwrap().data_store_uuid, ShieldLevel::Standard)
}

fn load(state: &State, url: &str, done: &[&str]) -> WebView {
    let web = state.web().unwrap();
    state.events.borrow_mut().clear();
    *state.shell_url.borrow_mut() = Some(url.to_owned());
    web.load_uri(url);
    assert!(spin_until(|| state.events.borrow().iter().any(|(n, _)| done.contains(&n.as_str())), 30), "{url} loaded: {:?}", state.events.borrow());
    web
}

fn open(state: &State, url: &str) -> WebView {
    load(state, url, &["finished"])
}

fn data(web: &WebView, name: &str) -> String {
    eval(web, &format!("return String(document.documentElement.dataset.{name});"), None)
}

fn grant(f: &Fixture, host: &str, allow: bool, remember: bool) {
    crate::extensions::answer(f.profile, "fixture01", host, allow, remember, f.tab);
}

fn send_late(state: &State, f: &Fixture, web: &WebView) -> String {
    eval(web, "delete document.documentElement.dataset.tarnLate; return 'ok';", None);
    let sent = "chrome.runtime.sendMessage({ hello: 'late' }).then(r => { document.documentElement.dataset.tarnLate = r && r.echo; }); return 'sent';";
    assert_eq!(eval(web, sent, Some(WORLD)), "sent", "the extension's world is still in the document");
    spin_until(
        || {
            forward(state, f);
            data(web, "tarnLate") != "undefined"
        },
        4,
    );
    data(web, "tarnLate")
}

fn shut_out(state: &State, f: &Fixture, url: &str, why: &str) {
    let web = state.web().unwrap();
    assert_eq!(send_late(state, f, &web), "undefined", "{why}: the document's world is no longer heard");
    let web = open(state, url);
    spin_until(|| false, 1);
    assert_eq!(data(&web, "tarnExt"), "undefined", "{why}: nothing runs in the next document");
    assert_eq!(eval(&web, "return String(window.blockedRan);", None), "1", "{why}: nor do the install's rules");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_agent_windows_view_in_the_users_profile_runs_no_extension_and_offers_no_passkeys() {
    on_display_thread(an_agent_windows_view_in_the_users_profile_runs_no_extension_and_offers_no_passkeys_in_a_view);
}

fn an_agent_windows_view_in_the_users_profile_runs_no_extension_and_offers_no_passkeys_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = view_with(&f, &f.core.disk.profile(f.profile).unwrap().data_store_uuid, ShieldLevel::Standard, true);
    spin_until(|| false, 3);
    assert!(state.ext.filters.borrow().is_empty() && state.ext.worlds.borrow().is_empty(), "the granted install is not attached");
    let web = open(&state, &server().url);
    spin_until(|| false, 1);
    assert_eq!(data(&web, "tarnExt"), "undefined", "its content script does not run");
    assert_eq!(eval(&web, "return String(window.blockedRan);", None), "1", "nor do its rules");
    let webauthn = "return typeof PublicKeyCredential + ' ' + typeof navigator.credentials;";
    assert_eq!(eval(&web, webauthn, None), "undefined undefined", "WebKitGTK offers pages no passkeys");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_tarn_extension_runs_isolated_messages_stores_and_blocks() {
    on_display_thread(a_tarn_extension_runs_isolated_messages_stores_and_blocks_in_a_view);
}

fn a_tarn_extension_runs_isolated_messages_stores_and_blocks_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let uuid = f.core.disk.profile(f.profile).unwrap().data_store_uuid;
    let state = persistent_view(&f);
    assert!(spin_until(|| state.ext.filters.borrow().len() == 1, 5), "the install's rules are wanted");
    spin_until(|| false, 3);
    let s = server();
    let web = open(&state, &s.url);
    let reply = || {
        forward(&state, &f);
        data(&web, "tarnReply")
    };
    assert!(spin_until(|| reply() == "content via tab", 40), "a message reaches the background and its answer comes back: {}", reply());
    assert_eq!(data(&web, "tarnExt"), "function", "the content script ran with chrome.runtime");
    let badge = crate::extensions::buttons(f.profile, Some(f.tab)).first().map(|b| b.state.badge_text.clone());
    assert_eq!(badge.as_deref(), Some("ok"), "the background's badge reaches the toolbar state");
    assert!(
        spin_until(
            || {
                forward(&state, &f);
                data(&web, "tarnStored") == "/"
            },
            20
        ),
        "storage answers the content script"
    );
    assert_eq!(f.core.disk.extension_storage(f.profile, "fixture01").unwrap(), [("seen".to_owned(), "\"/\"".to_owned())]);
    let web = open(&state, &format!("{}?q=1#top", s.url));
    assert!(spin_until(|| data(&web, "tarnExt") == "function", 5), "an address with a query is reached too");
    assert_eq!(eval(&web, "return getComputedStyle(document.getElementById('marker')).outlineWidth;", None), "7px", "as is its look");
    let handlers = state.ext.handlers.borrow().clone();
    crate::extensions::tests::reload_now(&f);
    spin_until(|| false, 1);
    assert_eq!(*state.ext.handlers.borrow(), handlers, "handing the view the same worlds again keeps its handlers");
    assert_eq!(send_late(&state, &f, &web), "late via tab", "the open page is still heard after its worlds are handed over again");
    let probe = "return [typeof chrome, typeof browser, typeof __tarnExtPost, typeof __tarnExtReceive, \
                 typeof (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers['tarn-ext-fixture01'])].join(',');";
    assert_eq!(eval(&web, probe, None), "undefined,undefined,undefined,undefined,undefined", "the page's own world sees none of it");
    assert_eq!(eval(&web, "return getComputedStyle(document.getElementById('marker')).outlineWidth;", None), "7px", "the content CSS applies");
    assert_eq!(eval(&web, "return String(window.okRan) + ',' + String(window.blockedRan);", None), "1,undefined", "the DNR rule blocked the script");
    let origin = browser_core::tarn_ext::origin_id(&uuid, "fixture01");
    let fetched = eval(&web, &format!("return await fetch('tarn-extension://{origin}/popup.html').then(() => 'loaded', () => 'refused');"), None);
    assert_eq!(fetched, "refused", "a web page cannot load the extension's origin");
    let stranger = WebView::new();
    let status = Rc::new(Cell::new(0));
    let seen = status.clone();
    stranger.connect_load_changed(move |w, e| {
        if e == LoadEvent::Finished {
            seen.set(w.main_resource().and_then(|r| r.response()).map_or(1, |r| r.status_code()));
        }
    });
    stranger.load_uri(&format!("tarn-extension://{origin}/popup.html"));
    assert!(spin_until(|| status.get() != 0, 20));
    assert_eq!(status.get(), 403, "the scheme handler refuses a view that is not the extension's own page");

    let page = crate::extensions::open_page(f.profile, "fixture01", engine::tarn_ext::PageKind::Popup).expect("the popup opens");
    let shown = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ext::show_page(page, &shown);
    assert!(spin_until(|| shown.first_child().is_some(), 20), "the popup opened");
    let popup = shown.first_child().and_then(|c| c.downcast::<WebView>().ok()).unwrap();
    let seen = || eval(&popup, "return document.getElementById('seen') ? document.getElementById('seen').textContent : 'none';", None);
    assert!(spin_until(|| seen() == "seen /", 20), "the popup's own script ran under its CSP and read storage: {}", seen());
    let frames = format!(
        "const add = src => new Promise(done => {{ const f = document.createElement('iframe'); f.onload = () => done(f); f.src = src; \
         document.body.appendChild(f); setTimeout(() => done(f), 3000); }}); \
         const own = await add('popup.html'); const blank = await add('about:blank'); \
         await add('{}from-popup'); await add('tarn-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/popup.html'); \
         return [own.contentDocument && own.contentDocument.getElementById('seen') ? 'own' : 'no own', \
         blank.contentDocument ? 'blank' : 'no blank'].join(',');",
        s.url
    );
    assert_eq!(eval(&popup, &frames, None), "own,blank", "the popup frames its own origin and about:blank");
    spin_until(|| false, 1);
    assert!(!s.hit("/from-popup"), "the popup cannot frame a web document");
    let own = popup.uri().map(|u| u.to_string());
    eval(&popup, &format!("location.href = '{}from-popup-top'; return 'ok';", s.url), None);
    spin_until(|| false, 2);
    assert!(!s.hit("/from-popup-top"), "the popup cannot navigate to a web document");
    assert_eq!(popup.uri().map(|u| u.to_string()), own, "the popup stays on its own page");
    crate::extensions::popup_closed(f.profile, "fixture01", page);
    assert!(spin_until(|| shown.first_child().is_none(), 5), "a closed popup leaves the panel");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_extension_page_opens_no_tab_by_itself_and_goes_when_it_closes_itself() {
    on_display_thread(an_extension_page_opens_no_tab_by_itself_and_goes_when_it_closes_itself_in_a_view);
}

fn an_extension_page_opens_no_tab_by_itself_and_goes_when_it_closes_itself_in_a_view() {
    let f = fixture("file");
    let gone = Rc::new(Cell::new(None));
    let linked = Rc::new(Cell::new(0));
    let (went, link) = (gone.clone(), linked.clone());
    let mut events = crate::extensions::connect();
    glib::MainContext::default().spawn_local(async move {
        use futures_util::StreamExt;
        while let Some(event) = events.next().await {
            match event {
                ext::Event::PageFailed { page } => went.set(Some(page)),
                ext::Event::PageLink { .. } => link.set(link.get() + 1),
                other => crate::extensions::on_event(other),
            }
        }
    });
    let page = crate::extensions::open_page(f.profile, "fixture01", engine::tarn_ext::PageKind::Popup).expect("the popup opens");
    let shown = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(&shown).build();
    window.present();
    ext::show_page(page, &shown);
    assert!(spin_until(|| shown.first_child().is_some(), 20), "the popup opened");
    let popup = shown.first_child().and_then(|c| c.downcast::<WebView>().ok()).unwrap();
    assert!(spin_until(|| eval(&popup, "return String(!!document.getElementById('seen'));", None) == "true", 20));
    // WebKit takes a script of the shell's for the user's, and what it starts within a second.
    let click = "for (const target of ['', '_blank']) { const a = document.createElement('a'); a.href = 'https://a.example/'; a.target = target; \
                 document.body.appendChild(a); a.click(); }";
    eval(&popup, &format!("{click} setTimeout(() => {{ {click} window.clicked = 1; }}, 1100); return 'ok';"), None);
    assert!(spin_until(|| eval(&popup, "return String(window.clicked);", None) == "1", 10));
    spin_until(|| false, 1);
    assert_eq!(linked.get(), 0, "only the user's own click opens a tab");
    ext::clicked(page);
    eval(&popup, &format!("{click} return 'ok';"), None);
    assert!(spin_until(|| linked.get() > 0, 10), "which does");
    spin_until(|| false, 1);
    assert_eq!(linked.get(), 1, "and opens one");
    popup.evaluate_javascript("window.close()", None, None, None::<&gio::Cancellable>, |_| {});
    assert!(spin_until(|| gone.get() == Some(page), 10), "the shell hears that the page closed itself");
    assert!(spin_until(|| shown.first_child().is_none(), 5));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_open_extension_page_reads_a_server_only_while_the_user_grants_it() {
    on_display_thread(an_open_extension_page_reads_a_server_only_while_the_user_grants_it_in_a_view);
}

fn an_open_extension_page_reads_a_server_only_while_the_user_grants_it_in_a_view() {
    let f = fixture_with("file", |dir| {
        let path = dir.join("manifest.json");
        let mut manifest: JsonValue = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        manifest["host_permissions"] = json!(["<all_urls>"]);
        std::fs::write(path, manifest.to_string()).unwrap();
    });
    bridge();
    let (granted, other) = (server(), server());
    let shown = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(&shown).build();
    window.present();
    let open_popup = || {
        let page = crate::extensions::open_page(f.profile, "fixture01", engine::tarn_ext::PageKind::Popup).expect("the popup opens");
        ext::show_page(page, &shown);
        assert!(spin_until(|| shown.first_child().is_some(), 20), "the popup opened");
        let popup = shown.first_child().and_then(|c| c.downcast::<WebView>().ok()).unwrap();
        assert!(spin_until(|| eval(&popup, "return String(!!document.getElementById('seen'));", None) == "true", 20));
        popup
    };
    let popup = open_popup();
    let fetches = |popup: &WebView, url: &str| {
        eval(popup, &format!("return await fetch('{url}').then(r => r.text()).then(t => String(t.length > 0), () => 'no');"), None)
    };
    let reads = |s: &Server| fetches(&popup, &format!("{}read", s.url));
    let site = granted.url.trim_end_matches('/');
    assert_eq!(reads(&granted), "no", "nothing is granted");
    assert!(!granted.hit("/read"), "and nothing asked");
    crate::extensions::set_server(f.profile, "fixture01", site, true).unwrap();
    assert!(spin_until(|| reads(&granted) == "true", 20), "the open page reads the server once it is granted");
    assert_eq!(reads(&other), "no", "another port is another server");
    assert!(!other.hit("/read"));
    assert_eq!(fetches(&popup, &format!("{}hop?{}read", granted.url, granted.url)), "true", "a redirect within the granted server");
    let hop = format!("/hop?{}read", other.url);
    assert_eq!(fetches(&popup, &format!("{site}{hop}")), "no", "a redirect to a server nobody granted");
    assert!(granted.hit(&hop) && !other.hit("/read"), "and that server is not asked");

    let shut = |popup: &WebView, why: &str| {
        assert!(spin_until(|| fetches(popup, &format!("{}read", granted.url)) == "no", 20), "{why}");
        let before = granted.hits.lock().unwrap().len();
        assert_eq!(fetches(popup, &format!("{}read", granted.url)), "no", "{why}");
        assert_eq!(granted.hits.lock().unwrap().len(), before, "{why}: nor is it asked");
    };
    let level = |site: Option<ShieldLevel>, profile: ShieldLevel| {
        set_site_level(&f, "127.0.0.1", site);
        set_profile_level(&f, profile);
        crate::extensions::levels_changed(f.profile);
    };
    crate::extensions::set_server(f.profile, "fixture01", site, false).unwrap();
    assert!(spin_until(|| shown.first_child().is_none(), 10), "taking the server back closes the page");

    let stream =
        format!("fetch('{}stream').then(async r => {{ const read = r.body.getReader(); while (!(await read.read()).done) window.got++; }})", granted.url);
    let socket = format!("new WebSocket('{}socket').onmessage = () => window.got++", granted.url.replace("http:", "ws:"));
    let (standard, locked) = (ShieldLevel::Standard, Some(ShieldLevel::Lockdown));
    for (server, change, open, path) in [
        (site, None, &stream, "/stream"),
        (site, Some((locked, standard)), &stream, "/stream"),
        (site, Some((None, ShieldLevel::Strict)), &stream, "/stream"),
        ("*", None, &socket, "/socket"),
        ("*", Some((locked, standard)), &socket, "/socket"),
    ] {
        let why = format!("{path} of {server}, {change:?}");
        granted.hits.lock().unwrap().clear();
        crate::extensions::set_server(f.profile, "fixture01", server, true).unwrap();
        let popup = open_popup();
        eval(&popup, &format!("window.got = 0; {open}; return 'ok';"), None);
        let got = || eval(&popup, "return String(window.got);", None).parse::<u32>().unwrap_or(0);
        assert!(spin_until(|| got() > 2, 20), "{why}: an answer that goes on");
        assert!(!granted.hit(&format!("{path} ended")), "{why}");
        drop(popup);
        if let Some((site, profile)) = change {
            level(site, profile);
        } else {
            crate::extensions::set_server(f.profile, "fixture01", server, false).unwrap();
        }
        assert!(spin_until(|| shown.first_child().is_none(), 10), "{why}: the page closes");
        assert!(spin_until(|| granted.hit(&format!("{path} ended")), 10), "{why}: and what it was still reading ends");
        shut(&open_popup(), &why);
        level(None, standard);
        for on in [true, false] {
            crate::extensions::set_server(f.profile, "fixture01", server, on).unwrap();
        }
        assert!(spin_until(|| shown.first_child().is_none(), 10), "{why}: closed for the next");
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_window_of_window_open_runs_extensions_only_at_its_openers_address() {
    on_display_thread(a_window_of_window_open_runs_extensions_only_at_its_openers_address_in_a_view);
}

fn a_window_of_window_open_runs_extensions_only_at_its_openers_address_in_a_view() {
    super::display_tests::rules_ready();
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = persistent_view(&f);
    assert!(spin_until(|| state.ext.filters.borrow().len() == 1, 5), "the install's rules are wanted");
    state.openers.set(true);
    let s = server();
    let web = open(&state, &s.url);
    assert!(spin_until(|| data(&web, "tarnExt") == "function", 20), "the opener runs it");
    for (path, runs) in [("", "function"), ("other", "undefined")] {
        state.events.borrow_mut().clear();
        state.turn.set(PopupTurn::Click);
        eval(&web, &format!("window.w = open('{}{path}'); return 'ok';", s.url), None);
        let id = || state.events.borrow().iter().find(|(n, _)| n == "popup").and_then(|(_, d)| d["view"].as_u64());
        assert!(spin_until(|| id().is_some(), 5), "/{path} opens a window");
        let mut taken = TarnWebView::new(Rc::new(|_, _| {}));
        take_popup(id().unwrap(), "taken");
        taken.set_prop("tab", Some(&json!("taken")));
        let window = taken.0.web().expect("the shell took the window over");
        assert!(spin_until(|| eval(&window, "return String(window.okRan);", None) == "1", 20), "/{path} loaded");
        spin_until(
            || {
                forward(&state, &f);
                false
            },
            3,
        );
        assert_eq!(data(&window, "tarnExt"), runs, "/{path}");
        assert_eq!(data(&window, "tarnReply"), "undefined", "/{path}: its messages reach nothing");
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn nothing_runs_in_a_private_or_lockdown_view_or_before_a_grant() {
    on_display_thread(nothing_runs_in_a_private_or_lockdown_view_or_before_a_grant_in_a_view);
}

fn nothing_runs_in_a_private_or_lockdown_view_or_before_a_grant_in_a_view() {
    let f = fixture("file");
    bridge();
    let s = server();
    let private = tab_view(&f, "private:ext-display", ShieldLevel::Standard);
    let web = open(&private, &s.url);
    spin_until(|| false, 1);
    assert_eq!(data(&web, "tarnExt"), "undefined", "a private view runs no extension");
    assert_eq!(eval(&web, "return String(window.blockedRan);", None), "1", "nor its rules");
    let persistent = persistent_view(&f);
    let web = open(&persistent, &s.url);
    spin_until(|| false, 1);
    assert_eq!(data(&web, "tarnExt"), "undefined", "an ungranted host runs nothing before the user answers");
    assert_eq!(eval(&web, "return String(window.blockedRan);", None), "1", "nor do the install's rules act there");

    grant(&f, "127.0.0.1", true, true);
    let uuid = f.core.disk.profile(f.profile).unwrap().data_store_uuid;
    let lockdown = tab_view(&f, &uuid, ShieldLevel::Lockdown);
    load(&lockdown, &s.url, &["finished", "failed"]);
    let empty = |state: &State, why: &str| {
        assert!(state.ext.store.borrow().is_none(), "{why}: asks no gate");
        assert!(state.ext.worlds.borrow().is_empty() && state.ext.added.borrow().is_empty(), "{why}: no user content");
        assert!(state.ext.handlers.borrow().is_empty() && state.ext.filters.borrow().is_empty(), "{why}: no handler, no rules");
    };
    empty(&lockdown, "a Lockdown view");
    f.core.disk.set_site_override(f.profile, "127.0.0.1", Some(ShieldLevel::Lockdown)).unwrap();
    f.core.profiles.borrow().get(&(false, f.profile)).unwrap().overrides.borrow_mut().insert("127.0.0.1".into(), ShieldLevel::Lockdown);
    let level = f.core.level(false, f.profile, Some(&Url::parse(&s.url).unwrap())).unwrap();
    assert_eq!(level, ShieldLevel::Lockdown, "the host override decides the view's level");
    let overridden = tab_view(&f, &uuid, level);
    load(&overridden, &s.url, &["finished", "failed"]);
    empty(&overridden, "a host set to Lockdown");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_unmodified_extension_connects_a_port_and_fires_an_alarm() {
    on_display_thread(an_unmodified_extension_connects_a_port_and_fires_an_alarm_in_a_view);
}

fn an_unmodified_extension_connects_a_port_and_fires_an_alarm_in_a_view() {
    let f = fixture_with("file", |dir| {
        let manifest_path = dir.join("manifest.json");
        let mut manifest: JsonValue = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        manifest.as_object_mut().unwrap().remove("browser_specific_settings");
        manifest["permissions"] = json!(["storage", "alarms", "declarativeNetRequest"]);
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();
        std::fs::write(
            dir.join("background.js"),
            "chrome.runtime.onConnect.addListener(p => p.onMessage.addListener(m => { chrome.alarms.create('soon', { delayInMinutes: 0.5 }); p.postMessage({ echo: m.hi }); }));\n\
             chrome.alarms.onAlarm.addListener(a => chrome.action.setBadgeText({ text: a.name }));",
        )
        .unwrap();
        std::fs::write(
            dir.join("content.js"),
            "const p = chrome.runtime.connect({ name: 'p' });\n\
             p.onMessage.addListener(m => { document.documentElement.dataset.tarnPort = m.echo; });\n\
             p.postMessage({ hi: 'port' });\n\
             chrome.storage.sync.set({ s: 1 }).then(() => chrome.storage.sync.get('s')).then(v => { document.documentElement.dataset.tarnSync = v.s; });",
        )
        .unwrap();
    });
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = persistent_view(&f);
    spin_until(|| false, 3);
    let web = open(&state, &server().url);
    let wait = |name: &str, want: &str, secs: u64| {
        spin_until(
            || {
                crate::extensions::tick();
                forward(&state, &f);
                data(&web, name) == want
            },
            secs,
        )
    };
    assert!(wait("tarnPort", "port", 40), "a port from the content script reaches the background and answers: {}", data(&web, "tarnPort"));
    assert!(wait("tarnSync", "1", 20), "storage.sync answers the content script: {}", data(&web, "tarnSync"));
    let badge = || crate::extensions::buttons(f.profile, Some(f.tab)).first().map(|b| b.state.badge_text.clone());
    assert!(
        spin_until(
            || {
                crate::extensions::tick();
                forward(&state, &f);
                badge().as_deref() == Some("soon")
            },
            60
        ),
        "the alarm fires and wakes the background page: {:?}",
        badge()
    );
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_cross_site_frame_runs_all_frames_scripts_only_with_a_grant_for_its_own_host() {
    on_display_thread(a_cross_site_frame_runs_all_frames_scripts_only_with_a_grant_for_its_own_host_in_a_view);
}

fn a_cross_site_frame_runs_all_frames_scripts_only_with_a_grant_for_its_own_host_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = persistent_view(&f);
    let s = server();
    let framed = format!("{}framed", s.url);
    let report = |web: &WebView| eval(web, "return String(window.report);", None);
    let web = open(&state, &framed);
    assert!(spin_until(|| report(&web) != "none", 10), "the frame on localhost loaded");
    spin_until(|| false, 2);
    assert_eq!(report(&web), "|", "a grant for the top page's host does not reach a cross-site frame");
    assert_eq!(data(&web, "tarnExt"), "function", "the top page's own script ran");

    grant(&f, "localhost", true, true);
    let web = open(&state, &framed);
    assert!(spin_until(|| report(&web) == UNSENT, 10), "the frame's own grant runs the all_frames script there: {}", report(&web));
    assert!(state.ext.allowed.borrow().keys().any(|(_, ix)| *ix == 1), "the frame's document was allowed by its own address");

    f.core.disk.set_site_override(f.profile, "localhost", Some(ShieldLevel::Lockdown)).unwrap();
    f.core.profiles.borrow().get(&(false, f.profile)).unwrap().overrides.borrow_mut().insert("localhost".into(), ShieldLevel::Lockdown);
    let web = open(&state, &framed);
    assert!(spin_until(|| report(&web) != "none", 10));
    spin_until(|| false, 2);
    assert_eq!(report(&web), "|", "a frame host set to Lockdown runs nothing even when granted");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_first_load_waits_for_the_installs_rules_at_most_the_limit() {
    on_display_thread(a_first_load_waits_for_the_installs_rules_at_most_the_limit_in_a_view);
}

fn a_first_load_waits_for_the_installs_rules_at_most_the_limit_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let uuid = f.core.disk.profile(f.profile).unwrap().data_store_uuid;
    let state = persistent_view(&f);
    let s = server();
    let first_load = |path: &str, seq: u64| {
        state.events.borrow_mut().clear();
        *state.load.borrow_mut() = Some((format!("{}{path}", s.url), seq));
        super::load(&state, None);
    };
    ext::hold_loads(uuid.clone(), ["fixture01".to_owned()].into());
    spin_until(|| false, 1);
    first_load("", 1);
    spin_until(|| false, 2);
    assert!(!s.hit("/"), "the first load waits while the installs load");
    crate::extensions::tests::reload_now(&f);
    assert!(spin_until(|| state.events.borrow().iter().any(|(n, _)| n == "finished"), 30), "it goes ahead once their rules attached");
    let web = state.web().unwrap();
    assert_eq!(eval(&web, "return String(window.okRan) + ',' + String(window.blockedRan);", None), "1,undefined", "the rule acts on that first page");

    ext::hold_loads(uuid.clone(), ["fixture01".to_owned()].into());
    spin_until(|| false, 1);
    first_load("stopped", 3);
    assert!(state.ext.waiting_load.borrow().is_some(), "the load waits for the hold");
    super::stop(&state, &web);
    assert!(state.ext.waiting_load.borrow().is_none());
    crate::extensions::tests::reload_now(&f);
    spin_until(|| false, 2);
    assert!(!s.hit("/stopped"), "a held load the user stopped does not start when the hold ends");

    ext::hold_loads(uuid, ["fixture01".to_owned()].into());
    spin_until(|| false, 1);
    let held = Instant::now();
    first_load("late", 2);
    assert!(spin_until(|| s.hit("/late"), 15), "a hold the shell never releases ends at the limit");
    assert!(held.elapsed() >= browser_core::tarn_ext::load_hold::LIMIT - Duration::from_millis(1500), "it held until the limit: {:?}", held.elapsed());
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_once_grant_that_ends_or_a_deny_stops_scripts_messages_and_rules() {
    on_display_thread(a_once_grant_that_ends_or_a_deny_stops_scripts_messages_and_rules_in_a_view);
}

fn a_once_grant_that_ends_or_a_deny_stops_scripts_messages_and_rules_in_a_view() {
    let f = fixture("file");
    bridge();
    let state = persistent_view(&f);
    let s = server();
    let ready = |web: &WebView| {
        spin_until(
            || {
                forward(&state, &f);
                data(web, "tarnReply") == "content via tab"
            },
            30,
        )
    };

    grant(&f, "127.0.0.1", true, false);
    let web = open(&state, &s.url);
    assert!(ready(&web), "a Once grant runs the script and answers it");
    assert_eq!(send_late(&state, &f, &web), "late via tab", "the world is heard while the grant lasts");
    assert_eq!(eval(&web, "return String(window.blockedRan);", None), "undefined", "the rules act while the grant lasts");
    crate::extensions::tab_closed(f.tab);
    shut_out(&state, &f, &s.url, "a Once grant whose tab closed");

    grant(&f, "127.0.0.1", true, false);
    let web = open(&state, &s.url);
    assert!(ready(&web), "a new Once grant runs it again");
    grant(&f, "127.0.0.1", false, false);
    shut_out(&state, &f, &s.url, "a Deny for this session");

    grant(&f, "127.0.0.1", true, true);
    let web = open(&state, &s.url);
    assert!(ready(&web), "Always allow runs it again");
    grant(&f, "127.0.0.1", false, true);
    shut_out(&state, &f, &s.url, "a remembered Deny");
    assert_eq!(f.core.disk.extension_hosts(f.profile, "fixture01").unwrap(), [("127.0.0.1".to_owned(), false)]);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_runtime_on_the_shell_thread_drives_views_on_the_gtk_thread() {
    on_display_thread(the_runtime_on_the_shell_thread_drives_views_on_the_gtk_thread_in_a_view);
}

type Job = Box<dyn FnOnce() + Send>;

/// The extension runtime on a thread of its own, as on the app's engine thread: it answers the
/// views' questions and runs the jobs the test sends, until the test hangs up.
fn shell_thread(jobs: std::sync::mpsc::Receiver<Job>, ready: std::sync::mpsc::Sender<(Id, u64, String)>) {
    let f = fixture("file");
    grant(&f, "127.0.0.1", true, true);
    let mut events = crate::extensions::connect();
    ready.send((f.profile, f.tab, f.core.disk.profile(f.profile).unwrap().data_store_uuid)).unwrap();
    loop {
        while let Ok(event) = events.try_recv() {
            crate::extensions::on_event(event);
        }
        match jobs.recv_timeout(Duration::from_millis(5)) {
            Ok(job) => job(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    crate::extensions::tests::shut_down();
    drop(f);
}

fn the_runtime_on_the_shell_thread_drives_views_on_the_gtk_thread_in_a_view() {
    let (jobs, inbox) = std::sync::mpsc::channel::<Job>();
    let (ready_tx, ready) = std::sync::mpsc::channel();
    let shell = std::thread::Builder::new().name("shell".into()).spawn(move || shell_thread(inbox, ready_tx)).unwrap();
    let (profile, tab, uuid) = ready.recv().unwrap();
    let ask = |job: Box<dyn FnOnce() -> JsonValue + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        jobs.send(Box::new(move || drop(tx.send(job())))).unwrap();
        let answer = RefCell::new(None);
        let arrived = || {
            if let Ok(a) = rx.try_recv() {
                *answer.borrow_mut() = Some(a);
            }
            answer.borrow().is_some()
        };
        assert!(spin_until(arrived, 10), "the shell thread answered");
        answer.take().unwrap()
    };
    let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() });
    state.level.set(ShieldLevel::Standard);
    *state.levels.borrow_mut() = Levels::parse(&json!({}), ShieldLevel::Standard);
    *state.profile.borrow_mut() = uuid.clone();
    *state.tab.borrow_mut() = format!("false-{tab}");
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let wanted = Build { key: StoreKey::parse(&uuid).unwrap(), level: ShieldLevel::Standard, lists: Vec::new() };
    *state.built.borrow_mut() = Some(wanted.clone());
    build(&state, &wanted, &[], None);
    assert!(spin_until(|| state.ext.filters.borrow().len() == 1, 10), "the shell handed the view its worlds and the granted rules");
    let s = server();
    let web = open(&state, &s.url);
    let forward = || {
        let messages: Vec<JsonValue> = {
            let mut events = state.events.borrow_mut();
            let (ext, rest): (Vec<_>, Vec<_>) = events.drain(..).partition(|(n, _)| n == "extensionMessage");
            *events = rest;
            ext.into_iter().map(|(_, d)| d).collect()
        };
        for m in messages {
            let (world, json) = (m["world"].as_str().unwrap().to_owned(), m["json"].as_str().unwrap().to_owned());
            jobs.send(Box::new(move || crate::extensions::message(profile, tab, &world, &json))).unwrap();
        }
    };
    let reply = || {
        forward();
        data(&web, "tarnReply")
    };
    assert!(spin_until(|| reply() == "content via tab", 40), "the background answers the content script across threads: {}", reply());
    assert_eq!(data(&web, "tarnExt"), "function", "the content script ran on the granted page");
    assert_eq!(eval(&web, "return String(window.okRan) + ',' + String(window.blockedRan);", None), "1,undefined", "the granted rules block");
    assert!(
        spin_until(
            || {
                forward();
                data(&web, "tarnStored") == "/"
            },
            20
        ),
        "storage answers the content script"
    );
    let badge = ask(Box::new(move || json!(crate::extensions::buttons(profile, Some(tab)).first().map(|b| b.state.badge_text.clone()))));
    assert_eq!(badge, json!("ok"), "the background's badge reaches the toolbar state");

    ask(Box::new(|| json!(crate::extensions::tests::asks().len())));
    let other = s.url.replace("127.0.0.1", "localhost");
    let web = open(&state, &other);
    spin_until(|| false, 1);
    assert_eq!(data(&web, "tarnExt"), "undefined", "an ungranted host runs nothing");
    let localhost = Note::Ask { profile, tab, install: "fixture01".into(), host: "localhost".into() };
    let asked = ask(Box::new(move || json!(crate::extensions::tests::asks().contains(&localhost))));
    assert_eq!(asked, json!(true), "the site prompt is raised for the ungranted host");

    let page =
        ask(Box::new(move || json!(crate::extensions::open_page(profile, "fixture01", engine::tarn_ext::PageKind::Popup)))).as_u64().expect("the popup opens");
    let shown = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ext::show_page(page, &shown);
    assert!(spin_until(|| shown.first_child().is_some(), 20), "the popup is made on the GTK thread");
    let popup = shown.first_child().and_then(|c| c.downcast::<WebView>().ok()).unwrap();
    let seen = || eval(&popup, "return document.getElementById('seen') ? document.getElementById('seen').textContent : 'none';", None);
    assert!(spin_until(|| seen() == "seen /", 20), "the popup reads the stored data through the shell: {}", seen());
    ask(Box::new(move || {
        crate::extensions::popup_closed(profile, "fixture01", page);
        JsonValue::Null
    }));
    assert!(spin_until(|| shown.first_child().is_none(), 5), "the closed popup leaves the panel");
    drop(jobs);
    shell.join().unwrap();
}

type Held = RefCell<Vec<Box<ext::Frame>>>;

/// Answers what the view asks, except the subframes' questions, which wait in `held`.
fn answer_but_frames(events: &RefCell<futures_channel::mpsc::UnboundedReceiver<ext::Event>>, held: &Held) {
    while let Ok(event) = events.borrow_mut().try_recv() {
        match event {
            ext::Event::Frame(frame) if !frame.main => held.borrow_mut().push(frame),
            other => crate::extensions::on_event(other),
        }
    }
}

/// Starts the shell's load of `url` without waiting for it.
fn start(state: &State, url: &str) {
    *state.shell_url.borrow_mut() = Some(url.to_owned());
    state.web().unwrap().load_uri(url);
}

fn allows_localhost(state: &State) -> bool {
    state.ext.allowed.borrow().values().flatten().any(|p| p.contains("localhost"))
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_frames_late_answer_allows_nothing_under_the_next_page() {
    on_display_thread(a_frames_late_answer_allows_nothing_under_the_next_page_in_a_view);
}

fn a_frames_late_answer_allows_nothing_under_the_next_page_in_a_view() {
    let f = fixture("file");
    grant(&f, "127.0.0.1", true, true);
    grant(&f, "localhost", true, true);
    let events = RefCell::new(crate::extensions::connect());
    let held = Held::default();
    let state = persistent_view(&f);
    assert!(spin_until(|| !state.ext.worlds.borrow().is_empty(), 5));
    let s = server();
    start(&state, &format!("{}framed", s.url));
    assert!(
        spin_until(
            || {
                answer_but_frames(&events, &held);
                !held.borrow().is_empty()
            },
            20
        ),
        "the frame's document waits for the gate"
    );
    state.events.borrow_mut().clear();
    start(&state, &s.url);
    let finished = || state.events.borrow().iter().any(|(n, _)| n == "finished");
    assert!(
        spin_until(
            || {
                answer_but_frames(&events, &held);
                finished()
            },
            30
        ),
        "the next page loaded"
    );
    for frame in held.take() {
        crate::extensions::on_event(ext::Event::Frame(frame));
    }
    spin_until(|| false, 1);
    assert!(!allows_localhost(&state), "the earlier page's frame adds nothing under the next page: {:?}", state.ext.allowed.borrow());
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_frame_runs_nothing_when_the_shell_cannot_be_asked() {
    on_display_thread(a_frame_runs_nothing_when_the_shell_cannot_be_asked_in_a_view);
}

fn a_frame_runs_nothing_when_the_shell_cannot_be_asked_in_a_view() {
    let f = fixture("file");
    grant(&f, "127.0.0.1", true, true);
    grant(&f, "localhost", true, true);
    let events = RefCell::new(crate::extensions::connect());
    let held = Held::default();
    let state = persistent_view(&f);
    assert!(spin_until(|| !state.ext.worlds.borrow().is_empty(), 5));
    let s = server();
    let web = state.web().unwrap();
    start(&state, &format!("{}framed", s.url));
    let report = || eval(&web, "return String(window.report);", None);
    let answered = || {
        answer_but_frames(&events, &held);
        for frame in held.take() {
            crate::extensions::on_event(ext::Event::Frame(frame));
        }
    };
    assert!(
        spin_until(
            || {
                answered();
                report() == UNSENT
            },
            20
        ),
        "the granted frame runs its script: {}",
        report()
    );
    assert!(allows_localhost(&state));
    drop(events);
    eval(&web, "window.report = 'none'; const f = document.querySelector('iframe'); f.src = f.src; return 'ok';", None);
    assert!(spin_until(|| report() == "|", 20), "the frame's next document runs nothing without the gate: {}", report());
    assert!(!allows_localhost(&state), "and its address is no longer allowed");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_frame_is_gated_whatever_its_query_holds() {
    on_display_thread(a_frame_is_gated_whatever_its_query_holds_in_a_view);
}

fn a_frame_is_gated_whatever_its_query_holds_in_a_view() {
    let f = fixture("file");
    grant(&f, "127.0.0.1", true, true);
    grant(&f, "localhost", true, true);
    let events = RefCell::new(crate::extensions::connect());
    let held = Held::default();
    let state = persistent_view(&f);
    assert!(spin_until(|| !state.ext.worlds.borrow().is_empty(), 5));
    let s = server();
    let web = state.web().unwrap();
    start(&state, &format!("{}framed", s.url));
    let report = || eval(&web, "return String(window.report);", None);
    let waits = || {
        answer_but_frames(&events, &held);
        !held.borrow().is_empty()
    };
    assert!(spin_until(waits, 20), "the first frame waits for the gate");
    held.take().into_iter().for_each(|frame| crate::extensions::on_event(ext::Event::Frame(frame)));
    assert!(spin_until(|| report() == UNSENT, 20), "the allowed frame runs its script: {}", report());
    for query in ["x=*", "*", "x=[a]*?"] {
        eval(
            &web,
            &format!(
                "window.report = 'none'; document.querySelector('iframe').src = '{}'; return 'ok';",
                s.url.replace("127.0.0.1", "localhost") + "frame?" + query
            ),
            None,
        );
        assert!(spin_until(waits, 20), "the frame at ?{query} waits for the gate too");
        for frame in held.take() {
            ext::answer(frame.request, Vec::new());
        }
        assert!(spin_until(|| report() == "|", 20), "refused, nothing runs at ?{query}: {}", report());
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_frame_of_the_page_still_shown_is_gated_against_that_page() {
    on_display_thread(a_frame_of_the_page_still_shown_is_gated_against_that_page_in_a_view);
}

fn a_frame_of_the_page_still_shown_is_gated_against_that_page_in_a_view() {
    let f = fixture("file");
    grant(&f, "127.0.0.1", true, true);
    grant(&f, "localhost", true, true);
    let events = RefCell::new(crate::extensions::connect());
    let state = persistent_view(&f);
    assert!(spin_until(|| !state.ext.worlds.borrow().is_empty(), 5));
    let s = server();
    let framed = format!("{}framed", s.url);
    let next = format!("{}next", s.url.replace("127.0.0.1", "localhost"));
    let held = Held::default();
    let pump = || {
        while let Ok(event) = events.borrow_mut().try_recv() {
            match event {
                ext::Event::Frame(frame) if frame.url.as_str() == next || !frame.main && held.borrow().iter().any(|f| f.main) => held.borrow_mut().push(frame),
                other => crate::extensions::on_event(other),
            }
        }
    };
    let web = state.web().unwrap();
    state.events.borrow_mut().clear();
    start(&state, &framed);
    let report = || eval(&web, "return String(window.report);", None);
    assert!(
        spin_until(
            || {
                pump();
                report() == UNSENT
            },
            20
        ),
        "the framed page and its frame run: {}",
        report()
    );
    start(&state, &next);
    assert!(
        spin_until(
            || {
                pump();
                held.borrow().iter().any(|f| f.main)
            },
            20
        ),
        "the next page waits for the gate"
    );
    eval(&web, "const f = document.querySelector('iframe'); f.src = f.src; return 'ok';", None);
    assert!(
        spin_until(
            || {
                pump();
                held.borrow().iter().any(|f| !f.main)
            },
            20
        ),
        "the shown page's frame loads again"
    );
    let frame = held.borrow().iter().find(|f| !f.main).map(|f| (f.url.to_string(), f.top.to_string())).unwrap();
    assert_eq!(frame.1, framed, "the frame {} is gated against the page it is in", frame.0);
    for frame in held.take() {
        crate::extensions::on_event(ext::Event::Frame(frame));
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_page_restored_from_the_back_forward_cache_is_still_heard() {
    on_display_thread(a_page_restored_from_the_back_forward_cache_is_still_heard_in_a_view);
}

fn a_page_restored_from_the_back_forward_cache_is_still_heard_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = persistent_view(&f);
    let s = server();
    let web = open(&state, &s.url);
    let reply = || {
        forward(&state, &f);
        data(&web, "tarnReply")
    };
    assert!(spin_until(|| reply() == "content via tab", 40), "the first page is heard: {}", reply());
    eval(&web, "window.kept = 'kept'; return 'ok';", None);
    open(&state, &format!("{}next", s.url));
    state.events.borrow_mut().clear();
    web.go_back();
    assert!(spin_until(|| state.events.borrow().iter().any(|(n, _)| n == "finished"), 30), "the first page came back");
    assert_eq!(eval(&web, "return String(window.kept);", None), "kept", "it came back from the back/forward cache");
    assert_eq!(send_late(&state, &f, &web), "late via tab", "the restored page is still heard");

    eval(&web, "history.pushState({}, '', '/pushed'); window.kept = 'pushed'; return 'ok';", None);
    open(&state, &format!("{}next", s.url));
    state.events.borrow_mut().clear();
    web.go_back();
    assert!(spin_until(|| state.events.borrow().iter().any(|(n, _)| n == "finished"), 30), "the page came back to its pushed entry");
    assert!(web.uri().is_some_and(|u| u.ends_with("/pushed")), "at its pushed entry: {:?}", web.uri());
    assert_eq!(eval(&web, "return String(window.kept);", None), "pushed", "it came back from the back/forward cache");
    assert_eq!(send_late(&state, &f, &web), "late via tab", "a page restored at an entry it pushed is still heard");

    open(&state, &format!("{}next", s.url));
    WebViewExt::settings(&web).expect("settings").set_enable_page_cache(false);
    state.events.borrow_mut().clear();
    web.go_back();
    assert!(spin_until(|| state.events.borrow().iter().any(|(n, _)| n == "finished"), 30), "the page loaded again at its pushed entry");
    assert_eq!(eval(&web, "return String(window.kept);", None), "undefined", "a fresh document, not the cached one");
    assert_eq!(send_late(&state, &f, &web), "late via tab", "a fresh document at a remembered entry draws its own tokens and is heard");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn execute_script_runs_in_the_installs_world_of_the_top_frame_and_answers() {
    on_display_thread(execute_script_runs_in_the_installs_world_of_the_top_frame_and_answers_in_a_view);
}

fn execute_script_runs_in_the_installs_world_of_the_top_frame_and_answers_in_a_view() {
    let f = fixture("file");
    bridge();
    grant(&f, "127.0.0.1", true, true);
    let state = persistent_view(&f);
    spin_until(|| false, 2);
    let s = server();
    let web = open(&state, &s.url);
    assert!(spin_until(|| data(&web, "tarnExt") == "function", 20), "the install's world is in the page");
    let (tx, rx) = futures_channel::mpsc::unbounded();
    ext::connect(tx);
    let rx = RefCell::new(rx);
    let world = engine::tarn_ext::World::for_install("fixture01").unwrap();
    let origin = Url::parse(&s.url).unwrap().origin().ascii_serialization();
    let answer = |tab: String, origin: &str, request: u64| {
        let run = engine::tarn_ext::ScriptRun {
            origin: origin.to_owned(),
            bootstrap: None,
            sources: vec!["document.documentElement.dataset.ran = typeof chrome; 'answer'".into()],
            frames: engine::tarn_ext::RunFrames::Top,
        };
        ext::run(f.profile, tab, world.clone(), run, request);
        let got = RefCell::new(None);
        assert!(
            spin_until(
                || {
                    if let Ok(ext::Event::ScriptDone { request: r, result, .. }) = rx.borrow_mut().try_recv()
                        && r == request
                    {
                        *got.borrow_mut() = Some(result);
                    }
                    got.borrow().is_some()
                },
                20
            ),
            "request {request} answered"
        );
        got.take().unwrap()
    };
    let tab = format!("false-{}", f.tab);
    assert_eq!(answer(tab.clone(), &origin, 1), Some("answer".to_owned()));
    assert_eq!(data(&web, "ran"), "object", "it ran in the install's world, which has chrome");
    assert_eq!(answer(tab, "http://127.0.0.1:1", 2), None, "never once the page shows another origin");
    assert_eq!(answer("false-999999".into(), &origin, 3), None, "a tab without a view answers that it did not run");
}

/// The windows on the display that are no page's, which a shell that draws only `page-N` never shows.
fn unseen_windows() -> Vec<gtk::Window> {
    let shown = gtk::Window::list_toplevels().into_iter().filter(|w| w.is_visible()).filter_map(|w| w.downcast::<gtk::Window>().ok());
    shown.filter(|w| !w.title().is_some_and(|t| t.starts_with("page-"))).collect()
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn nothing_but_pages_stands_on_a_display_the_shell_draws_pages_from() {
    on_display_thread(nothing_but_pages_stands_on_a_display_the_shell_draws_pages_from_in_a_view);
}

fn nothing_but_pages_stands_on_a_display_the_shell_draws_pages_from_in_a_view() {
    const FIELDS: &str = "for (const type of ['file', 'color']) { const field = document.createElement('input'); field.type = field.id = type; \
        document.body.append(field); }";
    let steps = [
        ("a file field", "document.getElementById('file').click();"),
        ("a colour field", "document.getElementById('color').click();"),
        ("printing", "setTimeout(() => print(), 0);"),
    ];
    let f = fixture("file");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (sink, mut events) = futures_channel::mpsc::unbounded();
    ext::listen(move |event| sink.unbounded_send(event).is_ok());
    let heard = asked.clone();
    glib::MainContext::default().spawn_local(async move {
        use futures_util::StreamExt;
        while let Some(event) = events.next().await {
            match event {
                ext::Event::PageAsks { page, name, .. } => heard.borrow_mut().push((page, name)),
                event => crate::extensions::on_event(event),
            }
        }
    });
    let window = |title: &str, held: &gtk::Box| {
        let window = gtk::Window::builder().title(title).default_width(500).default_height(300).child(held).build();
        window.present();
        window
    };
    let unseen = |step: &str| {
        spin_until(|| !unseen_windows().is_empty(), 1);
        let unseen: Vec<_> = unseen_windows().iter().map(|w| format!("{} {:?}", w.type_(), w.title())).collect();
        assert!(unseen.is_empty(), "{step} opened {unseen:?}");
    };

    let state = tab_view(&f, "burner:0123456789abcdef0123456789abcdef", ShieldLevel::Standard);
    state.cards.set(true);
    let shown = window("page-1", state.container());
    let web = state.web().unwrap();
    web.load_html(PAGE, Some("http://page.test/"));
    let said = |name: &str| state.events.borrow().iter().any(|(n, _)| n == name);
    assert!(spin_until(|| web.is_mapped() && said("finished"), 30), "the page loaded");
    eval(&web, FIELDS, None);
    for ((step, script), name) in steps.into_iter().zip(["files", "prompt", "notice"]) {
        state.events.borrow_mut().clear();
        eval(&web, &format!("{script} return 'ok';"), None);
        assert!(spin_until(|| said(name), 10), "{step} asks the shell: {:?}", state.events.borrow());
        unseen(step);
    }

    let inspector = web.inspector().unwrap();
    WebViewExt::settings(&web).unwrap().set_enable_developer_extras(true);
    state.inspectable.set(true);
    state.events.borrow_mut().clear();
    toggle_inspector(&state);
    assert!(spin_until(|| said("notice") && inspector.web_view().is_none(), 10), "a small window has no room for it: {:?}", state.events.borrow());
    unseen("the inspector in a small window");
    shown.set_default_size(1000, 700);
    assert!(spin_until(|| web.width() > 900, 10));
    toggle_inspector(&state);
    assert!(spin_until(|| inspector.is_attached(), 10), "the inspector is docked");
    // It undocks only once its own page has loaded.
    spin_until(|| false, 2);
    state.events.borrow_mut().clear();
    inspector.detach();
    unseen("the inspector's own window");
    assert!(inspector.is_attached() && !said("notice"), "it stays docked");
    toggle_inspector(&state);
    assert!(spin_until(|| inspector.web_view().is_none(), 10), "and closes as before");

    let page = crate::extensions::open_page(f.profile, "fixture01", engine::tarn_ext::PageKind::Popup).expect("the popup opens");
    let held = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ext::show_page(page, &held);
    let _own = window("page-2", &held);
    assert!(spin_until(|| held.first_child().is_some(), 20), "the popup opened");
    let popup = held.first_child().and_then(|c| c.downcast::<WebView>().ok()).unwrap();
    assert!(spin_until(|| eval(&popup, "return String(!!document.getElementById('seen'));", None) == "true", 20));
    eval(&popup, FIELDS, None);
    for ((step, script), name) in steps.into_iter().zip(["files", "notice", "print"]) {
        asked.borrow_mut().clear();
        eval(&popup, &format!("{script} return 'ok';"), None);
        assert!(spin_until(|| asked.borrow().contains(&(page, name)), 10), "{step} of an extension's page asks the shell: {:?}", asked.borrow());
        unseen(&format!("{step} of an extension's page"));
        assert_eq!(eval(&popup, "return 'here';", None), "here", "the page goes on");
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_file_or_colour_field_gets_what_the_user_picked_and_nothing_else() {
    on_display_thread(a_file_or_colour_field_gets_what_the_user_picked_and_nothing_else_in_a_view);
}

fn a_file_or_colour_field_gets_what_the_user_picked_and_nothing_else_in_a_view() {
    const FIELDS: &str = "<!doctype html><body><input type=file id=one accept='.pdf,image/png'><input type=file id=many multiple>\
        <input type=color id=colour value='#102030'></body>";
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.txt", "b.txt", "c.txt"].map(|name| dir.path().join(name).to_str().unwrap().to_owned());
    files.iter().for_each(|file| std::fs::write(file, "x").unwrap());
    let f = fixture("file");
    let mut shown = TarnWebView(tab_view(&f, "burner:0123456789abcdef0123456789abcdef", ShieldLevel::Standard), None);
    let state = shown.0.clone();
    state.cards.set(true);
    let window = gtk::Window::builder().title("page-1").default_width(500).default_height(300).child(state.container()).build();
    window.present();
    let web = state.web().unwrap();
    let last = |name: &str| state.events.borrow().iter().rev().find(|(n, _)| n == name).map(|(_, d)| d.clone());
    let load = || {
        state.events.borrow_mut().clear();
        web.load_html(FIELDS, Some("http://page.test/"));
        assert!(spin_until(|| web.is_mapped() && last("finished").is_some(), 30), "the page loaded");
    };
    let click = |id: &str, name: &str| {
        state.events.borrow_mut().clear();
        eval(&web, &format!("document.getElementById('{id}').click(); return 'ok';"), None);
        assert!(spin_until(|| last(name).is_some(), 10), "{id} asks for {name}: {:?}", state.events.borrow());
        last(name).unwrap()
    };
    let held = |id: &str| eval(&web, &format!("return [...document.getElementById('{id}').files].map(f => f.name).join();"), None);
    let colour = || eval(&web, "return document.getElementById('colour').value;", None);
    load();

    let asked = click("one", "files");
    assert_eq!((&asked["multiple"], &asked["types"]), (&json!(false), &json!(["image/png"])), "WebKitGTK names no file endings");
    eval(&web, "document.getElementById('many').click(); return 'ok';", None);
    spin_until(|| false, 1);
    assert_eq!(state.events.borrow().iter().filter(|(n, _)| n == "files").count(), 1, "one question at a time");
    shown.command("files", &json!({ "id": asked["id"].as_u64().unwrap() + 1, "files": [files[2]] }));
    shown.command("files", &json!({ "id": asked["id"], "files": [files[0]] }));
    assert!(spin_until(|| held("one") == "a.txt", 10), "{}", held("one"));

    let asked = click("many", "files");
    assert_eq!((&asked["multiple"], asked["types"].as_array().map(Vec::len)), (&json!(true), Some(0)));
    shown.command("files", &json!({ "id": asked["id"], "files": [files[0], files[1]] }));
    assert!(spin_until(|| held("many") == "a.txt,b.txt", 10), "{}", held("many"));
    let asked = click("many", "files");
    shown.command("files", &json!({ "id": asked["id"], "files": [] }));
    spin_until(|| false, 1);
    assert_eq!(held("many"), "a.txt,b.txt", "a cancel changes nothing");

    let old = click("one", "files");
    load();
    shown.command("files", &json!({ "id": old["id"], "files": [files[2]] }));
    spin_until(|| false, 1);
    assert_eq!(held("one"), "", "the next page gets nothing picked for the one before");
    click("one", "files");

    for (typed, accept, then) in [("#3366CC", true, "#3366cc"), ("red", true, "#3366cc"), ("#000000", false, "#3366cc")] {
        let before = colour();
        let asked = click("colour", "prompt");
        assert_eq!((asked["origin"].as_str(), asked["default"].as_str()), (Some("http://page.test"), Some(&*before.to_uppercase())));
        shown.command("answer", &json!({ "id": asked["id"], "accept": accept, "text": typed }));
        spin_until(|| colour() != before, 2);
        assert_eq!(colour(), then, "{typed}");
        assert_eq!(last("notice").is_some(), typed == "red", "{typed}");
    }

    let asked = click("colour", "prompt");
    eval(&web, "document.getElementById('colour').remove(); return 'ok';", None);
    spin_until(|| false, 1);
    shown.command("answer", &json!({ "id": asked["id"], "accept": true, "text": "#abcdef" }));
    assert!(last("notice").is_some(), "a field the page took away gets nothing");
}
