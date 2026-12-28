// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures_channel::oneshot;
use serde_json::Value as JsonValue;
use shield::ShieldLevel;
use url::Url;
use webkit6::glib;
use webkit6::prelude::*;

use super::policy::Levels;
use super::{State, scripts, session};
use crate::data::StoreKey;

pub struct Rules {
    pub level: ShieldLevel,
    pub levels: JsonValue,
    pub lists: Vec<String>,
    pub blocking: JsonValue,
    pub store: Option<String>,
    pub shown_in: Option<u64>,
}

pub const SLOT: &str = "tarn.hiddenViews";
pub const LIVE: u64 = 1 << 63;

/// What a hidden view saw: a page shown at its address, then the page's title and the text a
/// script read from it. The title is taken with the text: WebKitGTK may tell a page's title only
/// after it reports the load finished.
#[derive(Debug, PartialEq)]
pub enum Seen {
    Shown(Url),
    Read(String, String),
    Skipped,
}

enum Phase {
    Loading { started: bool },
    Reading,
    Done,
}

struct Browsing {
    run: u64,
    key: StoreKey,
    state: Rc<State>,
    seq: u64,
    target: String,
    phase: Phase,
    reply: Option<oneshot::Sender<Seen>>,
}

impl Browsing {
    fn end(&mut self) -> Option<oneshot::Sender<Seen>> {
        self.phase = Phase::Done;
        self.reply.take()
    }
}

thread_local! {
    static RUNS: RefCell<Vec<Browsing>> = const { RefCell::new(Vec::new()) };
    static SLOTS: RefCell<HashMap<u64, gtk::glib::WeakRef<gtk::Overlay>>> = RefCell::default();
}

pub struct Slot(gtk::Overlay);

impl Default for Slot {
    fn default() -> Self {
        let slot = gtk::Overlay::new();
        slot.set_can_target(false);
        slot.set_can_focus(false);
        Slot(slot)
    }
}

impl Slot {
    pub fn widget(&self) -> gtk::Widget {
        self.0.clone().upcast()
    }

    pub fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        if let Some(window) = value.and_then(JsonValue::as_u64).filter(|_| name == "window") {
            SLOTS.with_borrow_mut(|slots| {
                slots.retain(|_, s| s.upgrade().is_some());
                slots.insert(window, self.0.downgrade());
            });
        }
    }
}

fn with_run<R>(run: u64, f: impl FnOnce(&mut Browsing) -> R) -> Option<R> {
    RUNS.with_borrow_mut(|runs| runs.iter_mut().find(|b| b.run == run).map(f))
}

fn with_state<R>(state: &State, f: impl FnOnce(&mut Browsing) -> R) -> Option<R> {
    RUNS.with_borrow_mut(|runs| runs.iter_mut().find(|b| std::ptr::eq(Rc::as_ptr(&b.state), state)).map(f))
}

pub fn load(run: u64, url: Url, rules: Rules, reply: oneshot::Sender<Seen>) {
    if with_run(run, |_| ()).is_none() {
        let (key, state) = view(&url, rules);
        RUNS.with_borrow_mut(|runs| runs.push(Browsing { run, key, state, seq: 0, target: String::new(), phase: Phase::Done, reply: None }));
    }
    let Some((state, seq)) = with_run(run, |b| {
        b.seq += 1;
        b.target = url.to_string();
        b.phase = Phase::Loading { started: false };
        b.reply = Some(reply);
        (b.state.clone(), b.seq)
    }) else {
        return;
    };
    state.level.set(state.levels.borrow().level(&url));
    *state.load.borrow_mut() = Some((url.to_string(), seq));
    super::apply(&state);
    glib::timeout_add_local_once(Duration::from_millis(browser_core::browse::PAGE_TIMEOUT_MS), move || {
        if let Some(reply) = with_run(run, |b| if b.seq == seq { b.end() } else { None }).flatten() {
            reply.send(Seen::Skipped).ok();
        }
    });
}

fn reading(run: u64, reply: oneshot::Sender<Seen>) -> Option<(Rc<State>, u64)> {
    let found = with_run(run, move |b| match b.phase {
        Phase::Reading => {
            b.reply = Some(reply);
            Some((b.state.clone(), b.seq))
        }
        _ => {
            reply.send(Seen::Skipped).ok();
            None
        }
    });
    found.flatten()
}

fn answer(state: &State, seq: u64, text: String) {
    if let Some(reply) = with_state(state, |b| if b.seq == seq && matches!(b.phase, Phase::Reading) { b.end() } else { None }).flatten() {
        let title = state.web().and_then(|web| web.title()).map(|t| super::policy::title(&t)).unwrap_or_default();
        reply.send(Seen::Read(title, text)).ok();
    }
}

pub fn read(run: u64, script: String, reply: oneshot::Sender<Seen>) {
    let Some((state, seq)) = reading(run, reply) else { return };
    scripts::run(&state, Some(script), move |s, _, text| answer(s, seq, text));
}

pub fn still(run: u64, reply: oneshot::Sender<Seen>) {
    let Some((state, seq)) = reading(run, reply) else { return };
    let Some(web) = state.web() else { return answer(&state, seq, String::new()) };
    let weak = Rc::downgrade(&state);
    super::snapshot_texture(&state, &web, None, move |texture| {
        if let Some(state) = weak.upgrade() {
            let png = texture.map(|t| format!("data:image/png;base64,{}", glib::base64_encode(&t.save_to_png_bytes()))).unwrap_or_default();
            answer(&state, seq, png);
        }
    });
}

pub fn close(run: u64) {
    let Some(ended) = RUNS.with_borrow_mut(|runs| runs.iter().position(|b| b.run == run).map(|at| runs.remove(at))) else { return };
    ended.state.drop_view();
    if let Some(slot) = ended.state.container().parent().and_downcast::<gtk::Overlay>() {
        slot.remove_overlay(ended.state.container());
    }
    if matches!(ended.key, StoreKey::Burner(_)) {
        session::release(&ended.key);
    }
}

fn view(opener: &Url, rules: Rules) -> (StoreKey, Rc<State>) {
    let key = rules.store.as_deref().and_then(StoreKey::parse).unwrap_or_else(|| StoreKey::Burner(uuid::Uuid::new_v4().simple().to_string()));
    let state =
        Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), sink: Cell::new(Some(heard as super::Sink)), ..State::default() });
    *state.profile.borrow_mut() = key.prop();
    *state.opener.borrow_mut() = Some(opener.clone());
    *state.levels.borrow_mut() = Levels::parse(&rules.levels, rules.level);
    *state.lists.borrow_mut() = rules.lists;
    super::set_blocking(&state, &rules.blocking);
    if let Some(slot) = rules.shown_in.and_then(|w| SLOTS.with_borrow(|s| s.get(&w).and_then(gtk::glib::WeakRef::upgrade))) {
        state.container().set_can_target(false);
        slot.add_overlay(state.container());
    }
    (key, state)
}

fn heard(state: &State, name: &str, data: &JsonValue) {
    if name == "prompt" {
        return state.decline_all();
    }
    let outcome = with_state(state, |b| {
        let loading = match b.phase {
            Phase::Loading { started } => Some(started),
            Phase::Reading => None,
            Phase::Done => return None,
        };
        let seen = match (name, loading) {
            ("started", Some(_)) => {
                b.phase = Phase::Loading { started: true };
                return None;
            }
            ("finished", Some(true)) => match data["url"].as_str().and_then(|u| Url::parse(u).ok()) {
                Some(url) => Seen::Shown(url),
                None => Seen::Skipped,
            },
            ("stopped", Some(true)) | ("failed" | "certificate_error", Some(_)) | ("crashed", _) => Seen::Skipped,
            ("blocked", Some(_)) if state.main_pending.get() || data["url"].as_str() == Some(b.target.as_str()) => Seen::Skipped,
            _ => return None,
        };
        let reply = b.end();
        if matches!(seen, Seen::Shown(..)) {
            b.phase = Phase::Reading;
        }
        Some((reply?, seen))
    });
    if let Some((reply, seen)) = outcome.flatten() {
        reply.send(seen).ok();
    }
}

#[cfg(test)]
mod display_tests {
    use std::time::Instant;

    use serde_json::json;

    use super::*;

    fn spin_until(mut done: impl FnMut() -> bool, secs: u64) -> bool {
        let context = glib::MainContext::default();
        let end = Instant::now() + Duration::from_secs(secs);
        while !done() && Instant::now() < end {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    }

    /// A search page that promotes its own apps in a menu, a banner and a footer, and draws its
    /// results by script after that.
    const PROMOTES: &str = "<title>Engine</title>\
        <ul><li><a href='https://apps.promo.test/'>App</a><li><a href='https://store.promo.test/'>Store</a>\
        <li><a href='https://chat.promo.test/'>Chat</a><li><a href='https://news.promo.test/'>News</a><li><a href='https://forum.promo.test/'>Forum</a></ul>\
        <a href='https://banner.promo.test/'>Get the app</a><nav><h2><a href='https://nav.promo.test/'>More</a></h2></nav><ol></ol>\
        <footer><h2><a href='https://footer.promo.test/'>About</a></h2></footer>\
        <script>setTimeout(() => { for (let n = 1; n <= 6; n++) document.querySelector('ol').insertAdjacentHTML('beforeend',\
        `<li><a href='https://icon${n}.test/'>icon</a>` + (n % 2 ? `<h2><a href='https://result${n}.test/'>r</a></h2>` : `<a href='https://result${n}.test/'><h3>r</h3></a>`)); }, 800)</script>";

    fn proxy() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = [0; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let line = String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_owned();
                log.lock().unwrap().push(line.clone());
                let page = |body: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                let head = if line.contains("/start") {
                    "HTTP/1.1 302 Found\r\nLocation: http://192.168.7.7/secret\r\nContent-Length: 0\r\n\r\n".to_owned()
                } else if line.contains("/file") {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 4\r\nContent-Disposition: attachment; filename=\"a.zip\"\r\n\r\nzzzz"
                        .to_owned()
                } else if line.contains("/prompt") {
                    page("<title>Asks</title><script>document.title = String(confirm('ok?'))</script>")
                } else if line.contains("/engine") {
                    page(PROMOTES)
                } else {
                    page("<title>Tides</title><main><p>The tide turns twice a day.</p><a href=\"https://result.test/a\">a</a></main>")
                };
                let _ = stream.write_all(head.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}"), seen)
    }

    fn rules() -> Rules {
        Rules {
            level: ShieldLevel::Standard,
            levels: json!({ "*": "standard", "locked.test": "lockdown" }),
            lists: Vec::new(),
            blocking: json!({}),
            store: None,
            shown_in: None,
        }
    }

    fn answer(mut rx: oneshot::Receiver<Seen>, secs: u64) -> Option<Seen> {
        let mut got = None;
        spin_until(
            || {
                if let Ok(Some(seen)) = rx.try_recv() {
                    got = Some(seen);
                }
                got.is_some()
            },
            secs,
        );
        got
    }

    #[test]
    #[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
    fn the_hidden_view_reads_a_page_and_refuses_the_home_network_downloads_and_lockdown() {
        crate::display_tests::on_display_thread(the_hidden_view_reads_a_page_and_refuses_the_home_network_downloads_and_lockdown_in_a_view);
    }

    fn the_hidden_view_reads_a_page_and_refuses_the_home_network_downloads_and_lockdown_in_a_view() {
        let route = RefCell::new(session::route());
        let (proxy, requests) = proxy();
        let search = Url::parse("http://search.test/?q=tides").unwrap();
        let (tx, rx) = oneshot::channel();
        load(7, search.clone(), rules(), tx);
        let key = RUNS.with_borrow(|runs| runs[0].key.clone());
        let settings = webkit6::NetworkProxySettings::new(Some(&proxy), &[]);
        session::acquire(&key).unwrap().set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        let Some(Seen::Shown(shown)) = answer(rx, 30) else { panic!("the search page showed") };
        assert_eq!(shown.as_str(), search.as_str());
        let (tx, rx) = oneshot::channel();
        read(7, engine::page_scripts::result_links_script(&shown).unwrap(), tx);
        assert_eq!(answer(rx, 20), Some(Seen::Read("Tides".into(), "https://result.test/a".into())), "the result links are read in the isolated world");

        let (tx, rx) = oneshot::channel();
        load(7, Url::parse("http://a.test/engine").unwrap(), rules(), tx);
        let Some(Seen::Shown(shown)) = answer(rx, 20) else { panic!("the engine's page showed") };
        let (tx, rx) = oneshot::channel();
        read(7, engine::page_scripts::result_links_script(&shown).unwrap(), tx);
        let results: Vec<String> = (1..=6).map(|n| format!("https://result{n}.test/")).collect();
        assert_eq!(answer(rx, 20), Some(Seen::Read("Engine".into(), results.join("\n"))), "the engine's own promotions are no results");

        let start = std::time::Instant::now();
        let (tx, rx) = oneshot::channel();
        load(7, Url::parse("http://a.test/start").unwrap(), rules(), tx);
        assert_eq!(answer(rx, 20), Some(Seen::Skipped), "a redirect into the home network ends the page");
        assert!(start.elapsed() < Duration::from_millis(browser_core::browse::PAGE_TIMEOUT_MS), "at once, not by the timeout");
        assert!(requests.lock().unwrap().iter().all(|l| !l.contains("192.168.7.7")), "and is never requested: {:?}", requests.lock().unwrap());

        let start = std::time::Instant::now();
        let (tx, rx) = oneshot::channel();
        load(7, Url::parse("http://a.test/file").unwrap(), rules(), tx);
        assert_eq!(answer(rx, 20), Some(Seen::Skipped), "a download is no page");
        assert!(start.elapsed() < Duration::from_millis(browser_core::browse::PAGE_TIMEOUT_MS), "at once, not by the timeout");
        assert!(route.borrow_mut().try_recv().is_err(), "and is never saved or listed");

        let (tx, rx) = oneshot::channel();
        load(7, Url::parse("http://a.test/prompt").unwrap(), rules(), tx);
        let Some(Seen::Shown(shown)) = answer(rx, 20) else { panic!("the page showed") };
        let (tx, rx) = oneshot::channel();
        read(7, engine::page_scripts::result_links_script(&shown).unwrap(), tx);
        let Some(Seen::Read(title, _)) = answer(rx, 20) else { panic!("the page was read") };
        assert_eq!(title, "false", "its prompt was declined unseen");

        let seen = requests.lock().unwrap().len();
        let (tx, rx) = oneshot::channel();
        load(7, Url::parse("http://locked.test/").unwrap(), rules(), tx);
        assert_eq!(answer(rx, 20), Some(Seen::Skipped), "a Lockdown site is never loaded");
        assert_eq!(requests.lock().unwrap().len(), seen, "nor requested");

        let (tx, mut rx) = oneshot::channel();
        load(8, search, rules(), tx);
        assert_ne!(RUNS.with_borrow(|runs| runs[1].key.clone()), key, "every run has a store of its own");
        close(8);
        assert!(rx.try_recv().is_err(), "a closed run's view answers nothing");
        close(7);
        assert!(RUNS.with_borrow(Vec::is_empty));
    }

    #[test]
    #[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
    fn a_live_clip_is_pictured_unseen_in_the_profiles_own_store() {
        crate::display_tests::on_display_thread(a_live_clip_is_pictured_unseen_in_the_profiles_own_store_in_a_view);
    }

    fn a_live_clip_is_pictured_unseen_in_the_profiles_own_store_in_a_view() {
        let (proxy, requests) = proxy();
        let key = StoreKey::parse("display-live-clips").unwrap();
        let own = session::acquire(&key).unwrap();
        let settings = webkit6::NetworkProxySettings::new(Some(&proxy), &[]);
        own.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        let mut slot = Slot::default();
        slot.set_prop("window", Some(&json!(3)));
        let window = gtk::Window::new();
        window.set_default_size(800, 600);
        window.set_child(Some(&slot.widget()));
        slot.widget().set_opacity(0.);
        window.present();
        let live = Rules { store: Some(key.prop()), shown_in: Some(3), ..rules() };
        let run = LIVE | 1;
        let (tx, rx) = oneshot::channel();
        load(run, Url::parse("http://clip.test/").unwrap(), live, tx);
        assert!(matches!(answer(rx, 30), Some(Seen::Shown(..))), "the clip's page showed");
        let (tx, rx) = oneshot::channel();
        still(run, tx);
        let Some(Seen::Read(_, png)) = answer(rx, 20) else { panic!("the view answered") };
        assert!(png.starts_with("data:image/png;base64,") && png.len() > 100, "a picture of the unseen view: {png:.40}");

        let (tx, rx) = oneshot::channel();
        load(run, Url::parse("http://a.test/start").unwrap(), Rules { store: Some(key.prop()), shown_in: Some(3), ..rules() }, tx);
        assert_eq!(answer(rx, 20), Some(Seen::Skipped), "a redirect into the home network ends the clip");
        assert!(requests.lock().unwrap().iter().all(|l| !l.contains("192.168.7.7")));
        close(run);
        assert!(slot.0.first_child().is_none(), "the view leaves the window");
        assert_eq!(session::acquire(&key), Some(own), "the profile's store stays open");
    }
}
