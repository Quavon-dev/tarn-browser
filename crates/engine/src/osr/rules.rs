// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What holds in a page from before its first load. Every page starts on a blank one, and goes on
//! to its address once Chromium confirmed what it must not load without.

use serde_json::{Value, json};

use super::*;
use crate::page_scripts::{ALWAYS_VISIBLE, SITE_SCRIPT_WORLD, new_document_script};
use crate::tarn_ext::ExtensionView;

/// A DevTools call before the first load; the page does not load if a `required` one fails.
#[derive(Debug, PartialEq)]
pub(super) struct Step {
    pub method: &'static str,
    pub params: Value,
    pub required: bool,
}

/// Has Chromium answer the page's passkey requests from an authenticator that holds none, as CEF
/// has no switch of its own for one page.
pub(super) const REFUSE_PASSKEYS: &str = "WebAuthn.enable";

pub(super) const ADD_SCRIPT: &str = "Page.addScriptToEvaluateOnNewDocument";

impl Rules {
    pub(super) fn steps(&self) -> Vec<Step> {
        let step = |method, params, required| Step { method, params, required };
        let mut steps = Vec::new();
        if self.refuse_passkeys {
            steps.push(step(REFUSE_PASSKEYS, json!({}), true));
        }
        if self.lockdown {
            // A service worker the site registered before it was set to Lockdown would still run.
            steps.push(step("Network.enable", json!({}), true));
            steps.push(step("Network.setBypassServiceWorker", json!({ "bypass": true }), true));
            return steps;
        }
        // The page agent runs new-document scripts only once the Page domain is enabled.
        steps.push(step("Page.enable", json!({}), false));
        steps.extend(self.site_scripts.iter().map(|source| step(ADD_SCRIPT, new_document_script(source, Some(SITE_SCRIPT_WORLD)), false)));
        steps.push(step(ADD_SCRIPT, new_document_script(ALWAYS_VISIBLE, None), false));
        steps
    }
}

/// A script Chromium runs in each new document, and how often it was replaced.
#[derive(Default)]
pub(super) struct Registered {
    turn: Cell<u32>,
    id: RefCell<Option<String>>,
    /// What `sync_script` registered last, or asked for; a failure clears it.
    now: RefCell<Option<String>>,
}

impl Registered {
    /// Registers a script with `params` in place of the last one, or only removes that.
    pub(super) fn replace(self: &Rc<Self>, host: &BrowserHost, calls: &Rc<Calls>, params: Option<Value>) {
        fn forget(host: &BrowserHost, calls: &Rc<Calls>, id: String) {
            call(host, calls, "Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": id }), |_| {});
        }
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        if let Some(old) = self.id.take() {
            forget(host, calls, old);
        }
        let Some(params) = params else { return };
        let (this, weak, again) = (self.clone(), Rc::downgrade(calls), host.clone());
        call(host, calls, ADD_SCRIPT, params, move |added| {
            let id = added.as_ref().and_then(|a| a["identifier"].as_str()).map(str::to_owned);
            if let (Some(id), Some(calls)) = (this.added(turn, id), weak.upgrade()) {
                forget(&again, &calls, id);
            }
        });
    }

    /// Chromium answered the registration of `turn` with `id`, or refused it. Returns the id when
    /// another script took this one's place in the meantime.
    fn added(&self, turn: u32, id: Option<String>) -> Option<String> {
        if self.turn.get() != turn {
            return id;
        }
        if id.is_none() {
            self.now.take();
        }
        self.id.replace(id);
        None
    }
}

impl OsrView {
    /// Puts the page's rules and extensions in place, then loads `url`, a page's `link` or the
    /// user's own. Chromium answers DevTools in order, so the last answer means all are.
    pub(super) fn begin(&self, rules: &Rules, ext: Option<Extended>, url: &str, link: bool) {
        let refused = Rc::new(Cell::new(false));
        let host = self.host();
        for step in rules.steps() {
            let (refused, required) = (refused.clone(), step.required);
            match &host {
                Some(host) => call_raw(host, &self.calls, None, step.method, &step.params.to_string(), move |result| {
                    refused.set(refused.get() || required && result.is_none());
                }),
                None => refused.set(refused.get() || required),
            }
        }
        if self.page.tarn.borrow().page.is_some()
            && let Some(host) = &host
        {
            tarn::first(&self.page, host);
        }
        if let Some(ext) = ext {
            self.set_extension_gate(ext.gate);
            ext.scripts.into_iter().for_each(|scripts| self.add_extension_scripts(scripts));
        }
        let shield = filter::shield_for(&self.page.seat.profile);
        self.page.filtered.set(shield.zip(Url::parse(url).ok()).is_some_and(|(shield, url)| (shield.site_for)(&url).filtered));
        self.page.sync_page_script();
        self.page.held.replace(Some((url.to_owned(), link)));
        let weak = Rc::downgrade(&self.page);
        let start = move |_: Option<&[u8]>| {
            if let Some(page) = weak.upgrade() {
                page.start(refused.get());
            }
        };
        match host {
            Some(host) => {
                let (calls, last) = (self.calls.clone(), host.clone());
                seats::pay(&self.page, &host, move || call_raw(&last, &calls, None, "Page.enable", "{}", start));
            }
            None => start(None),
        }
    }
}

impl PageState {
    /// Lets a held page load its address, unless Chromium `refused` what it may not load without;
    /// such a page never loads anything.
    pub(super) fn start(self: &Rc<Self>, refused: bool) {
        self.unsafe_to_load.set(refused);
        let host = self.browser.borrow().as_ref().and_then(|b| b.host());
        if let (Some(storage), Some(host)) = (self.handover.take(), host) {
            self.handover_script.replace(&host, &self.calls, Some(new_document_script(&handover::write_script(&storage), Some("tarn"))));
            let weak = Rc::downgrade(self);
            return call_raw(&host, &self.calls, None, "Page.enable", "{}", move |_| {
                if let Some(page) = weak.upgrade() {
                    page.start(refused);
                }
            });
        }
        if let Some((url, link)) = self.held.take() {
            self.go(&url, link);
        }
    }

    /// Keeps `storage` for the first load, which has yet to start.
    pub(super) fn hand_over(&self, storage: Storage) {
        if !self.lockdown && self.held.borrow().is_some() {
            self.handover.replace(Some(storage));
        }
    }

    /// The handed-over storage is for the first page only, whether that loads or fails.
    pub(super) fn end_handover(&self) {
        let host = self.browser.borrow().as_ref().and_then(|b| b.host());
        if let Some(host) = host {
            self.handover_script.replace(&host, &self.calls, None);
        }
    }

    /// Loads `url` for the shell, a page's `link` or the user's own; a held page goes there later.
    pub(super) fn go(&self, url: &str, link: bool) {
        if let Some(held) = self.held.borrow_mut().as_mut() {
            *held = (url.to_owned(), link);
            return;
        }
        if self.unsafe_to_load.get() {
            return self.emit(Event::Failed { url: Url::parse(url).ok(), code: 0, message: "Tarn could not open this page safely.".to_owned() });
        }
        if self.covered.take() {
            self.uncovered.set(true);
        }
        *self.shell_load.borrow_mut() = Url::parse(url).ok();
        self.link_load.set(link);
        let frame = self.browser.borrow().as_ref().and_then(|b| b.main_frame());
        if let Some(frame) = frame {
            frame.load_url(Some(&CefString::from(url)));
        }
    }

    /// The profile's YouTube script (S24), not where blocking is paused or in a Lockdown page.
    fn wanted_page_script(&self) -> Option<String> {
        seats::page_script(&self.seat.profile).filter(|_| self.filtered.get() && !self.lockdown && self.tarn.borrow().page.is_none())
    }

    /// Has Chromium run the script the page should have from its next document on, in the page's
    /// own world, as it must change what the page itself sees.
    pub(super) fn sync_page_script(&self) {
        self.sync_script(&self.page_script, self.wanted_page_script(), None);
    }

    /// The lists' element hiding for a document at `url`, before any script of it runs.
    pub(super) fn sync_hiding(&self, url: &Url) {
        self.sync_script(&self.hiding, self.wanted_hiding(url), Some("tarn"));
    }

    /// The same for the document at `url` that just started, in case Chromium does not have the script
    /// yet or refused it; nothing where it ran already.
    pub(super) fn hide_now(&self, url: &Url) {
        if let Some(script) = self.wanted_hiding(url) {
            self.run_isolated(&script, false, |_| {});
        }
    }

    fn wanted_hiding(&self, url: &Url) -> Option<String> {
        let script = filter::frame_hiding_of(&self.seat.profile, url, url).filter(|_| !self.lockdown)?;
        Some(format!("if (globalThis.tarnHides !== document && {script}) globalThis.tarnHides = document;"))
    }

    fn sync_script(&self, script: &Rc<Registered>, wanted: Option<String>, world: Option<&str>) {
        if *script.now.borrow() == wanted {
            return;
        }
        let host = self.browser.borrow().as_ref().and_then(|b| b.host());
        if let Some(host) = host {
            let params = wanted.as_deref().map(|source| new_document_script(source, world));
            script.now.replace(wanted);
            script.replace(&host, &self.calls, params);
        }
    }
}

#[cfg(test)]
mod tests {
    use shield::ShieldLevel;

    use super::*;

    const STANDARD: &str = "https://standard.test/";
    const LOCKDOWN: &str = "https://lockdown.test/";
    const PAUSED: &str = "https://paused.test/";

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    /// A page without a browser, past its first blank one, and what it told the shell.
    fn page_of(rules: Rules) -> (Rc<PageState>, Rc<RefCell<Vec<Event>>>) {
        crate::chromium::close_in(i64::MAX, i64::MAX);
        let seat = Seat::in_memory();
        let site_for = |u: &Url| {
            let level = if u.host_str() == Some("lockdown.test") { ShieldLevel::Lockdown } else { ShieldLevel::Standard };
            nav_policy::Site { filtered: u.host_str() != Some("paused.test"), ..nav_policy::Site::new(level) }
        };
        seats::set_shield(&seat, crate::request_filter::Shield { site_for: Box::new(site_for), matcher: Default::default() }, Default::default());
        let heard = Rc::new(RefCell::new(Vec::new()));
        let log = heard.clone();
        let sink = move |e| {
            if let OsrEvent::Engine(e) = e {
                log.borrow_mut().push(e);
            }
        };
        let page = Rc::new(PageState::new(seat, By::User, &rules, Url::parse("file:///tmp/a/page.html").ok(), Rc::new(sink), Rc::new(|_| {})));
        page.held.take();
        (page, heard)
    }

    fn typed(page: &PageState, to: &str) -> bool {
        page.go(to, false);
        page.refuses(None, 0, url(to), true, false)
    }

    fn clicked(page: &PageState, to: &str) -> bool {
        page.refuses(None, 0, url(to), true, false)
    }

    #[test]
    fn an_unused_computer_is_woken_rarely() {
        let idle = std::time::Duration::from_secs(2);
        assert_eq!(crate::osr::beat(idle / 2).as_millis(), 8);
        assert_eq!(crate::osr::beat(idle).as_millis(), if cfg!(windows) { 500 } else { 8 });
    }

    #[test]
    fn a_tab_without_a_page_gets_no_title() {
        assert_eq!(super::super::page_title("about:blank"), "");
        assert_eq!(super::super::page_title("News"), "News");
    }

    #[test]
    fn a_held_page_stays_blank_and_silent_until_its_rules_hold() {
        let (page, heard) = page_of(Rules::default());
        page.held.replace(Some((STANDARD.into(), false)));
        assert!(page.refuses(None, 0, url(STANDARD), true, false) && !page.refuses(None, 0, url("about:blank"), false, false));
        page.go(PAUSED, false);
        assert_eq!(*page.held.borrow(), Some((PAUSED.to_owned(), false)), "a later address takes the first one's place");
        assert!(heard.borrow().is_empty());
        page.start(false);
        assert!(!page.refuses(None, 0, url(PAUSED), true, false));
    }

    #[test]
    fn a_page_whose_process_ends_before_it_loads_says_so_and_loads_nothing() {
        let (page, heard) = page_of(Rules::default());
        page.held.replace(Some((STANDARD.into(), false)));
        let id = listed(page.clone());
        super::super::Gate::new(id, page.seat.clone(), false, false).on_render_process_terminated(None, TerminationStatus::PROCESS_CRASHED, 0, None);
        page.start(false);
        assert!(matches!(heard.borrow()[..], [Event::ContentProcessTerminated]));
        assert!(page.shell_load.borrow().is_none());
        PAGES.with_borrow_mut(|p| p.remove(&id));
    }

    #[test]
    fn storage_is_taken_only_before_the_first_load_and_never_at_lockdown() {
        let storage = || Storage::new("https://standard.test", "{}".into()).unwrap();
        let held = |rules| {
            let (page, _) = page_of(rules);
            page.held.replace(Some((STANDARD.into(), false)));
            page.hand_over(storage());
            page
        };
        assert!(held(Rules { lockdown: true, ..Default::default() }).handover.borrow().is_none());
        let page = held(Rules::default());
        assert!(page.handover.borrow().is_some());
        page.start(false);
        assert!(page.handover.borrow().is_none());
        page.hand_over(storage());
        assert!(page.handover.borrow().is_none(), "the page is on its way");
    }

    #[test]
    fn a_page_whose_rules_chromium_refused_never_loads() {
        let (page, heard) = page_of(Rules::default());
        page.held.replace(Some((STANDARD.into(), false)));
        page.start(true);
        assert!(typed(&page, PAUSED) && clicked(&page, STANDARD));
        assert_eq!(heard.borrow().iter().filter(|e| matches!(e, Event::Failed { .. })).count(), 2);
    }

    #[test]
    fn lockdown_loads_only_past_service_workers_and_gets_no_script() {
        let rules = Rules { lockdown: true, refuse_passkeys: true, site_scripts: vec!["x".into()], ..Default::default() };
        let steps = rules.steps();
        assert!(steps.iter().all(|s| s.required && s.method != ADD_SCRIPT));
        assert!(steps.iter().any(|s| s.method == "Network.setBypassServiceWorker" && s.params == json!({ "bypass": true })));
        assert!(steps.iter().any(|s| s.method == REFUSE_PASSKEYS));
    }

    #[test]
    fn site_scripts_run_in_a_world_of_their_own() {
        let steps = Rules { site_scripts: vec!["mine".into()], ..Default::default() }.steps();
        let scripts: Vec<&Value> = steps.iter().filter(|s| s.method == ADD_SCRIPT).map(|s| &s.params).collect();
        assert_eq!(scripts, [&json!({ "source": "mine", "worldName": SITE_SCRIPT_WORLD }), &json!({ "source": ALWAYS_VISIBLE })]);
        assert!(!steps.iter().any(|s| s.method == REFUSE_PASSKEYS));
    }

    #[test]
    fn a_page_leaves_and_enters_lockdown_only_through_the_shell() {
        let (page, heard) = page_of(Rules { lockdown: true, ..Default::default() });
        assert!(!typed(&page, LOCKDOWN));
        assert!(typed(&page, STANDARD) && clicked(&page, STANDARD));
        assert!(matches!(&heard.borrow()[..], [Event::ShieldLevelChanged(_), Event::RebuildForLink(_)]));
        let (page, heard) = page_of(Rules::default());
        assert!(typed(&page, LOCKDOWN));
        let entered = heard.borrow_mut().remove(0);
        assert!(if cfg!(target_os = "macos") { matches!(entered, Event::WebEngineRequired(_)) } else { matches!(entered, Event::ShieldLevelChanged(_)) });
    }

    #[test]
    fn an_address_opened_anyway_leads_to_no_other_on_the_local_network() {
        let hop = |page: &PageState, to: &str| page.refuses(None, 0, url(to), false, true);
        let device = "http://192.168.1.1/";
        let opened = || {
            let (page, heard) = page_of(Rules::default());
            page.anyway.replace(Some(nav_policy::OpenedAnyway::new(url(device))));
            assert!(!typed(&page, device));
            (page, heard)
        };
        let refused = |heard: &RefCell<Vec<Event>>, to: &str| {
            heard
                .borrow()
                .iter()
                .any(|e| matches!(e, Event::Blocked { url, message, .. } if url.as_str() == to && message == nav_policy::LOCAL_NETWORK_BLOCKED))
        };
        let other = "http://192.168.1.2/";
        let (page, heard) = opened();
        assert!(!hop(&page, "https://192.168.1.1:8443/a") && hop(&page, other) && refused(&heard, other));
        let (page, heard) = opened();
        assert!(!hop(&page, STANDARD) && hop(&page, device) && refused(&heard, device), "a public hop goes on as a link");
        let (page, _) = page_of(Rules::default());
        assert!(!typed(&page, device) && !hop(&page, other), "a typed address leads where it did");
        let app_link = || {
            let (page, heard) = page_of(Rules::default());
            page.anyway.replace(Some(nav_policy::OpenedAnyway::this_computer()));
            assert!(!typed(&page, "http://localhost:3000/"));
            (page, heard)
        };
        let (page, heard) = app_link();
        assert!(!hop(&page, "http://127.0.0.1:8080/") && !hop(&page, "http://[::1]:5173/") && hop(&page, device) && refused(&heard, device));
        let (page, heard) = app_link();
        assert!(!hop(&page, STANDARD) && hop(&page, device) && refused(&heard, device), "nor by way of a public address");
    }

    #[test]
    fn a_refused_link_into_the_local_network_is_told_from_a_pop_up() {
        let (page, heard) = page_of(Rules::default());
        let device = "http://192.168.1.1/";
        for (clicked, told) in [(Some(LinkOpen::NewTab { background: true }), Some(url(device))), (Some(LinkOpen::Peek), Some(url(device))), (None, None)] {
            page.open_link(url(device), true, true, WindowOpenDisposition::NEW_BACKGROUND_TAB, clicked);
            assert!(matches!(heard.borrow_mut().drain(..).as_slice(), [Event::Protected(..), Event::PopupBlocked(Some(_))]));
            assert_eq!(page.refused_link.take(), told, "{clicked:?}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn chromium_leaves_pop_ups_to_tarn() {
        use cef::{CefString, ImplApp, ImplCommandLine};
        cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
        let mut line = cef::command_line_create().unwrap();
        crate::osr::OsrApp::new(String::new(), false).on_before_command_line_processing(None, Some(&mut line));
        assert_eq!(line.has_switch(Some(&CefString::from("disable-popup-blocking"))), 1);
    }

    #[test]
    fn a_pop_up_needs_a_click_and_a_click_opens_one() {
        let agent = || Rules { agent_gate: Some(Rc::new(|_: &Url| false)), ..Default::default() };
        let lockdown = || Rules { lockdown: true, ..Default::default() };
        let asks = |page: &PageState, click| page.open_link(url(STANDARD), true, click, WindowOpenDisposition::NEW_FOREGROUND_TAB, None);
        for rules in [Rules::default(), lockdown(), agent()] {
            let (page, heard) = page_of(rules);
            for _ in 0..5 {
                asks(&page, false);
            }
            assert!(matches!(heard.borrow().as_slice(), [Event::PopupBlocked(Some(u))] if u.as_str() == STANDARD), "without a click, told once");
        }
        let (page, heard) = page_of(Rules::default());
        page.popup_turn.set(crate::view_policy::PopupTurn::Click);
        asks(&page, true);
        asks(&page, true);
        assert!(matches!(heard.borrow().as_slice(), [Event::OpenTab { .. }, Event::PopupBlocked(Some(_))]), "two from one click");
        for rules in [lockdown(), agent()] {
            let (page, heard) = page_of(rules);
            for _ in 0..4 {
                asks(&page, true);
            }
            assert!(
                matches!(heard.borrow().as_slice(), [Event::OpenTab { .. }, Event::OpenTab { .. }, Event::OpenTab { .. }, Event::PopupBlocked(Some(_))]),
                "three in ten seconds"
            );
        }
    }

    #[test]
    fn a_page_under_a_card_starts_nothing_until_the_card_is_gone() {
        let (page, heard) = page_of(Rules::default());
        assert!(!clicked(&page, STANDARD), "without a card it goes where it likes");
        page.emit(Event::HttpsRefused(url(PAUSED)));
        heard.borrow_mut().clear();
        assert!(clicked(&page, STANDARD) && page.refuses(None, 0, url(STANDARD), false, false));
        assert!(heard.borrow().is_empty(), "and nobody is told");
        page.history_step.replace(vec![url(STANDARD)]);
        assert!(!page.refuses(None, 0, url(STANDARD), false, false) && page.covered.get(), "Back and Reload go on");
        assert!(!page.refuses(None, 0, url(PAUSED), false, true), "with their redirects");
        page.committed(0, STANDARD, None);
        assert!(!clicked(&page, PAUSED), "the next page is free");
        page.covered.set(true);
        assert!(!typed(&page, PAUSED) && clicked(&page, STANDARD), "the user's next load takes the card away, and the page waits for it");
        page.emit(Event::Blocked { url: url(PAUSED), message: String::new(), category: None });
        assert!(!page.covered.get(), "a notice is no card");
        page.emit(Event::Failed { url: Some(url(PAUSED)), code: -105, message: String::new() });
        assert!(!page.covered.get(), "Chromium shows its own error page");
    }

    #[test]
    fn an_address_chromium_writes_differently_is_still_the_users_next_load() {
        let (page, _) = page_of(Rules::default());
        page.emit(Event::HttpsRefused(url(PAUSED)));
        page.go("https://next.test/a|b?c|d", false);
        for other in [
            "https://next.test/a%7Cb",
            "https://next.test/a%7Cc?c|d",
            "https://other.test/a%7Cb?c|d",
            "http://next.test/a%7Cb?c|d",
            "https://next.test/a%7Cb?c%7Cd",
        ] {
            assert!(clicked(&page, other), "{other} is the page's own");
        }
        assert!(!clicked(&page, "https://next.test/a%7Cb?c|d"));
    }

    #[test]
    fn a_page_under_a_card_stays_until_the_users_next_load_shows_or_ends() {
        let under_a_card = || {
            let (page, _) = page_of(Rules::default());
            page.emit(Event::HttpsRefused(url(PAUSED)));
            page.go(PAUSED, false);
            page
        };
        let moves = |page: &PageState| !page.refuses(None, 0, url(STANDARD), false, false);
        let page = under_a_card();
        assert!(!page.covered.get() && !moves(&page), "the card is gone, the page still waits");
        assert!(!page.refuses(None, 0, url(PAUSED), true, false) && !moves(&page), "only the user's load goes on");
        assert!(!page.refuses(None, 0, url("https://next.test/"), false, true), "with its redirects");
        page.history_step.replace(vec![url(STANDARD)]);
        assert!(moves(&page), "and Back and Reload");
        page.committed(0, PAUSED, None);
        assert!(moves(&page), "the next page is free");
        let page = under_a_card();
        page.load_ended();
        assert!(moves(&page), "a load that ends without a page leaves the one before free");
        let page = under_a_card();
        page.stepped_within();
        assert!(moves(&page), "so does a step within it");
        let page = under_a_card();
        page.emit(Event::HttpsRefused(url(PAUSED)));
        page.load_ended();
        assert!(!moves(&page), "under the next card it waits again");
    }

    #[test]
    fn an_agents_page_keeps_to_its_sites() {
        let (page, heard) = page_of(Rules { agent_gate: Some(Rc::new(|u: &Url| u.as_str() == STANDARD)), ..Default::default() });
        assert!(!clicked(&page, STANDARD));
        assert!(clicked(&page, PAUSED) && page.refuses(None, 0, url(PAUSED), false, true));
        assert!(matches!(&heard.borrow()[..], [Event::AgentHeld(_), Event::AgentHeld(_)]));
        let (page, _) = page_of(Rules::default());
        assert!(!clicked(&page, PAUSED));
    }

    #[test]
    fn only_the_file_the_user_picked_opens() {
        const FILE: &str = "file:///tmp/a/page.html";
        let (page, _) = page_of(Rules { file: true, ..Default::default() });
        assert!(!typed(&page, FILE));
        assert!(clicked(&page, FILE), "a page's link cannot lead there");
        page.history_step.replace(vec![url(FILE)]);
        assert!(!clicked(&page, FILE), "Back and Reload can");
        assert!(typed(&page, "file:///etc/passwd"));
        let (page, _) = page_of(Rules::default());
        assert!(typed(&page, FILE));
    }

    #[test]
    fn the_youtube_script_follows_the_profile_the_site_and_lockdown() {
        let (page, _) = page_of(Rules::default());
        seats::set_page_script(&page.seat, Some("skip"));
        assert!(!clicked(&page, STANDARD));
        assert_eq!(page.wanted_page_script().as_deref(), Some("skip"));
        assert!(!clicked(&page, PAUSED));
        assert_eq!(page.wanted_page_script(), None);
        assert!(!clicked(&page, STANDARD));
        seats::set_page_script(&page.seat, None);
        assert_eq!(page.wanted_page_script(), None);
        let (page, _) = page_of(Rules { lockdown: true, ..Default::default() });
        seats::set_page_script(&page.seat, Some("skip"));
        assert!(!typed(&page, LOCKDOWN));
        assert_eq!(page.wanted_page_script(), None);
    }

    #[test]
    fn element_hiding_is_for_the_site_a_page_goes_to() {
        let hides = |rules, to: &str| {
            let (page, _) = page_of(rules);
            let site_for = |u: &Url| nav_policy::Site { filtered: u.host_str() != Some("paused.test"), ..nav_policy::Site::new(ShieldLevel::Standard) };
            let matcher = shield::matcher::Matcher::new(&["##.ad\nstandard.test##.promo\n"], &[], &[]);
            seats::set_shield(&page.seat, crate::request_filter::Shield { site_for: Box::new(site_for), matcher }, Default::default());
            page.wanted_hiding(&url(to))
        };
        assert!(hides(Rules::default(), STANDARD).is_some_and(|s| s.contains("\"standard.test\"") && s.contains(".ad{") && s.contains(".promo{")));
        assert_eq!(hides(Rules::default(), PAUSED), None);
        assert_eq!(hides(Rules { lockdown: true, ..Default::default() }, STANDARD), None);
    }

    #[test]
    fn a_page_told_to_refuse_downloads_starts_none() {
        let refuses = |rules| {
            let (page, _) = page_of(rules);
            !may_download(listed(page))
        };
        assert!(refuses(Rules { refuse_downloads: true, ..Default::default() }));
        assert!(!refuses(Rules::default()));
    }

    /// The page under an id, as Chromium's handlers know it.
    fn listed(page: Rc<PageState>) -> u64 {
        let id = NEXT_PAGE.replace(NEXT_PAGE.get() + 1);
        PAGES.with_borrow_mut(|p| p.insert(id, page));
        id
    }

    #[test]
    fn a_load_that_ends_without_a_page_leaves_no_origin_that_may_ask() {
        let (page, _) = page_of(Rules::default());
        let id = listed(page.clone());
        assert!(!typed(&page, STANDARD) && page.may_identify(&url(STANDARD), 0));
        page.history_step.replace(vec![url(PAUSED)]);
        Load::new(id).on_loading_state_change(None, 0, 0, 0);
        assert!(!page.may_identify(&url(STANDARD), 0));
        assert!(page.history_step.borrow().is_empty());
    }

    #[test]
    fn a_step_within_the_document_uses_up_its_credit() {
        let (page, _) = page_of(Rules::default());
        let id = listed(page.clone());
        page.history_step.replace(vec![url(PAUSED)]);
        page.loading.set(true);
        page.stepped_within();
        assert!(!page.history_step.borrow().is_empty(), "the step has yet to load");
        page.loading.set(false);
        page.stepped_within();
        assert!(page.history_step.borrow().is_empty());
        PAGES.with_borrow_mut(|p| p.remove(&id));
    }

    #[test]
    fn only_a_new_document_ends_a_load() {
        let (page, _) = page_of(Rules::default());
        let id = listed(page.clone());
        let moved = |page: &PageState| match page.address(PAUSED.into(), || (true, false)) {
            Some(OsrEvent::Address(_)) => Some(false),
            Some(OsrEvent::Engine(Event::UrlChanged { can_go_back: true, .. })) => Some(true),
            _ => None,
        };
        for _ in ["a page", "its reload"] {
            page.committed(id, PAUSED, None);
            assert!(page.settling.take());
            assert_eq!(moved(&page), Some(false));
            assert_eq!(moved(&page), Some(true), "pushState or a fragment");
            assert!(!page.settling.get());
        }
        assert!(!typed(&page, STANDARD));
        assert_eq!(moved(&page), None, "the tab already names where the user goes");
        PAGES.with_borrow_mut(|p| p.remove(&id));
    }

    #[test]
    fn only_the_entry_picked_from_the_history_is_the_users() {
        let list = json!({ "currentIndex": 1, "entries": [{ "id": 7, "url": STANDARD }, { "id": 9, "url": PAUSED }] });
        assert_eq!(history_entry(Some(&list), 7), Some(url(STANDARD)));
        assert_eq!(history_entry(Some(&list), 8), None);
        assert_eq!(history_entry(None, 7), None);
    }

    #[test]
    fn a_question_about_another_app_names_no_site_chromium_did_not_name() {
        let (page, heard) = page_of(Rules::default());
        assert!(clicked(&page, "mailto:a@b.test"));
        assert!(matches!(&heard.borrow()[..], [Event::ExternalScheme { origin: None, .. }]));
    }

    #[test]
    fn a_refused_redirect_of_the_shells_download_says_so_once() {
        let (page, heard) = page_of(Rules::default());
        let id = listed(page.clone());
        let told = Rc::new(Cell::new(0));
        let asked = told.clone();
        let requested = crate::downloads::Requested::new(None, move |r| asked.set(asked.get() + if r.is_err() { 1 } else { 10 }));
        page.shell_downloads.borrow_mut().push((STANDARD.to_owned(), requested));
        shell_download_refused(id, PAUSED);
        assert!(heard.borrow().is_empty() && told.get() == 0);
        shell_download_refused(id, STANDARD);
        shell_download_refused(id, STANDARD);
        assert!(matches!(&heard.borrow()[..], [Event::DownloadFailed { id: None, .. }]));
        assert_eq!(told.get(), 1, "whoever asked for it hears that it did not start");
    }

    #[test]
    fn another_sites_page_takes_the_last_picture_away() {
        let (page, _) = page_of(Rules::default());
        let painted = || PageFrame { width: 1, height: 1, rgba: [0; 4].into() };
        page.wipe_painted(STANDARD);
        page.frame.replace(Some(painted()));
        page.layers.borrow_mut().view = Some(painted());
        page.wipe_painted(&format!("{STANDARD}next"));
        assert!(page.frame.borrow().is_some() && page.layers.borrow().view.is_some());
        page.wipe_painted(PAUSED);
        assert!(page.frame.borrow().is_none() && page.layers.borrow().view.is_none());
    }

    #[test]
    fn only_a_picture_nothing_shows_is_painted_over() {
        let mut used = Vec::new();
        let mut paint = |blue: u8| to_rgba([blue, 1, 2, 3].as_ptr(), 1, 1, &mut used).unwrap().rgba;
        let (shown, next) = (paint(9), paint(8));
        assert_eq!((&*shown, &*next), (&[2, 1, 9, 3][..], &[2, 1, 8, 3][..]));
        let place = shown.as_ptr();
        drop(shown);
        let last = paint(7);
        assert!(last.as_ptr() == place && *last == [2, 1, 7, 3] && *next == [2, 1, 8, 3]);
    }

    #[test]
    fn an_open_list_is_drawn_on_a_copy_of_the_page() {
        let picture = |byte: u8, wide: usize| PageFrame { width: wide as u32, height: 1, rgba: vec![byte; wide * 4].into() };
        let list = Rect { x: 1, y: 0, width: 1, height: 1 };
        let mut layers = Layers { view: Some(picture(0, 2)), popup: Some((list, picture(9, 1))), ..Layers::default() };
        assert_eq!(*layers.composed(1.0).unwrap().rgba, [0, 0, 0, 0, 9, 9, 9, 9]);
        layers.popup = None;
        assert_eq!(*layers.composed(1.0).unwrap().rgba, [0; 8]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn an_open_list_goes_once_its_page_scrolls() {
        let (page, _) = page_of(Rules::default());
        let shape = Rc::new(Shape { scale: Cell::new(1.0), ..Default::default() });
        let painter = Painter::new(1, shape, page.frame.clone(), page.layers.clone(), page.told.clone());
        let picture = |byte: u8| PageFrame { width: 1, height: 1, rgba: [byte; 4].into() };
        let list = Rect { x: 0, y: 0, width: 1, height: 1 };
        *page.layers.borrow_mut() = Layers { view: Some(picture(0)), popup_rect: Some(list.clone()), ..Layers::default() };
        painter.on_scroll_offset_changed(None, 0.0, 5.0);
        assert!(page.layers.borrow().popup_rect.is_some() && page.frame.borrow().is_none(), "a scroll from before the list showed");
        page.layers.borrow_mut().popup = Some((list, picture(9)));
        painter.on_scroll_offset_changed(None, 0.0, 9.0);
        assert!(page.layers.borrow().popup.is_none() && page.layers.borrow().popup_rect.is_none());
        assert_eq!(*page.frame.take().unwrap().rgba, [0; 4]);
    }

    #[test]
    fn calls_a_closed_page_never_answered_end_with_nothing() {
        let calls = Rc::new(Calls::default());
        let (ended, held) = (Rc::new(Cell::new(false)), calls.clone());
        let done = ended.clone();
        calls.waiting.borrow_mut().insert(1, (None, Box::new(move |answer| done.set(answer.is_none() && held.waiting.borrow().is_empty()))));
        calls.end();
        assert!(ended.get() && Rc::strong_count(&calls) == 1);
    }

    #[test]
    fn calls_to_a_frame_that_went_end_with_nothing() {
        let calls = Calls::default();
        let ended = Rc::new(RefCell::new(Vec::new()));
        for (id, session) in [(1, None), (2, Some("a")), (3, Some("b"))] {
            let ended = ended.clone();
            calls.waiting.borrow_mut().insert(id, (session.map(str::to_owned), Box::new(move |answer| ended.borrow_mut().push((id, answer.is_none())))));
        }
        calls.end_sessions(&[Some("a".into())]);
        assert_eq!(*ended.borrow(), [(2, true)]);
        assert_eq!(calls.waiting.borrow().len(), 2, "the page and another frame may still answer");
    }

    #[test]
    fn a_script_chromium_refused_is_asked_for_again() {
        let script = Registered::default();
        let ask = |turn| {
            script.turn.set(turn);
            script.now.replace(Some("s".into()));
        };
        ask(1);
        assert_eq!(script.added(1, None), None);
        assert!(script.now.borrow().is_none());
        ask(2);
        ask(3);
        assert_eq!(script.added(2, Some("old".into())), Some("old".into()), "replaced meanwhile");
        assert_eq!(script.added(2, None), None);
        assert!(script.now.borrow().is_some(), "an older answer says nothing about the last script");
        assert_eq!(script.added(3, Some("new".into())), None);
        assert_eq!(script.id.borrow().as_deref(), Some("new"));
    }

    #[test]
    fn one_thread_wakes_the_shell_at_every_time_asked_for() {
        let (woken, wakes) = mpsc::channel();
        let later = timer(Arc::new(move || {
            woken.send(Instant::now()).ok();
        }));
        let start = Instant::now();
        let asked = [60, 20].map(|ms| start + Duration::from_millis(ms));
        let later = std::thread::spawn(move || (asked.map(|at| later.send(at).unwrap()), later).1).join().unwrap();
        for at in [asked[1], asked[0]] {
            assert!(wakes.recv_timeout(Duration::from_secs(5)).unwrap() >= at);
        }
        drop(later);
        assert!(wakes.recv().is_err(), "the thread ends with its sender");
    }

    #[test]
    fn a_composition_is_counted_as_chromium_counts() {
        assert_eq!(["日本語", "a😀b"].map(|t| [0, 3, 5, t.len()].map(|at| utf16(t, at))), [[0, 1, 3, 3], [0, 4, 3, 4]]);
    }

    #[test]
    fn a_page_that_cannot_say_what_sleeping_would_lose_says_nothing() {
        use crate::page_scripts::kept;
        assert_eq!(kept(""), None);
        assert!(kept(r#"{"edited":true,"x":0,"y":0}"#).is_some_and(|k| k.edited));
        assert!(kept(r#"{"edited":false,"x":0,"y":9}"#).is_some_and(|k| !k.edited && k.scroll == (0., 9.)));
    }

    #[test]
    fn browsers_chromium_makes_itself_get_a_client_that_closes_them() {
        assert!(Pump::new().default_client().is_some_and(|c| c.life_span_handler().is_some()));
    }
}
