// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What other apps and macOS hand to Tarn: links, space files, and whether Tarn is the default
//! browser. All of it comes from outside, so the core judges every address first.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use browser_core::incoming::WindowMode;
use browser_core::{incoming, prefs, space_share, tabs};
use rune::Tx;

use super::windows::Start;
use super::*;

/// How often Settings asks macOS again who opens web links.
const ASK_EVERY: Duration = Duration::from_secs(2);

/// How long after the launch macOS may still hand over the links Tarn was started with.
const LAUNCH_LINKS: Duration = Duration::from_secs(30);

/// A link another app opened with Tarn.
pub fn open_url(s: &mut State, url: &str, tx: &mut Tx) {
    s.launched.retain(|(_, at)| at.elapsed() < LAUNCH_LINKS);
    let same = |(launched, _): &(String, Instant)| url::Url::parse(launched).ok() == url::Url::parse(url).ok();
    if let Some(ix) = s.launched.iter().position(same) {
        s.launched.remove(ix);
        return;
    }
    let (links, dropped) = incoming::admit_links(&mut s.incoming, Instant::now(), vec![url.to_owned()]);
    if dropped > 0 {
        return s.show_toast(incoming::dropped_notice(dropped));
    }
    let (files, links) = space_share::split_opened(links);
    if !files.is_empty() {
        return open_files(s, &files, tx);
    }
    let localhost = prefs::LOCALHOST_FROM_APPS.on(&s.core.disk);
    let mini = incoming::in_mini_window(prefs::MINI_WINDOW.on(&s.core.disk), links.len());
    for (url, typed) in links.iter().filter_map(|l| incoming::app_link(l, localhost)) {
        s.place_link_window(tx);
        if mini && s.open_mini(url.as_str(), typed, tx) {
            continue;
        }
        tx.focus_window(s.at.clone());
        s.new_tab(url.as_str());
        let Some(key) = s.model.active else { continue };
        s.app_linked(key, typed);
        if !typed {
            s.live_mut(key).typed = None;
        }
    }
}

/// What the only argument of a launch asks for: a window action of the Linux desktop entry.
pub(super) fn window_action(args: &[impl AsRef<OsStr>]) -> Option<WindowMode> {
    let [arg] = args else { return None };
    incoming::window_mode(arg.as_ref().to_str()?)
}

/// A later launch than the one that started Tarn. Its links and files come to `open_url` and
/// `open_files`; one that names neither brings the window in front forward.
#[cfg(any(target_os = "linux", test))]
pub fn open_args(s: &mut State, launch: rune::LaunchArgs, tx: &mut Tx) {
    let args = launch.args();
    if let Some(mode) = window_action(args) {
        if incoming::admit(&mut s.incoming, Instant::now(), 1) == 1 {
            s.show(&s.front.clone());
            s.open_asked(mode, tx);
        }
    } else if !args.iter().any(|a| ["http://", "https://", "file:"].iter().any(|link| a.to_string_lossy().to_ascii_lowercase().starts_with(link))) {
        super::windows::reopened(s, true, tx);
        tx.focus_window(s.front.clone());
    }
}

/// Space files opened from Finder or dropped on the Dock icon.
pub fn open_files(s: &mut State, paths: &[PathBuf], tx: &mut Tx) {
    s.place_link_window(tx);
    tx.focus_window(s.at.clone());
    match space_share::single(paths) {
        Ok(Some(path)) => s.open_space_file(path, tx),
        Ok(None) => {}
        Err(e) => s.show_toast(e),
    }
}

impl State {
    /// Opens the window a launch asked for; the first launch turns its own window into it, unless that
    /// came back as a temporary space, which nothing else opens in, or others still open in front of it.
    pub(super) fn launch_asked(&mut self, mode: WindowMode) {
        match mode {
            _ if self.model.confined.is_some() || !self.restore.is_empty() => self.launch_window = Some(mode),
            WindowMode::Private => self.private_space(),
            WindowMode::Burner => self.open_burner(),
        }
    }

    pub(super) fn open_asked(&mut self, mode: WindowMode, tx: &mut Tx) {
        self.open_window(if mode == WindowMode::Private { Start::Private } else { Start::Burner }, tx);
    }

    /// Judges the tab's load as a link of no page: Shield refuses it, or any hop of it, into the local
    /// network, except to this computer where `loopback` says the setting allows it.
    pub(super) fn app_linked(&self, key: TabKey, loopback: bool) {
        if loopback { tabs::set_app_link(&self.core, key) } else { self.set_link(key, Some(None)) }
    }

    /// Puts the browser window used last in place; one that shows a burner tab or a temporary space
    /// takes no links, so another or a new one does.
    fn place_link_window(&mut self, tx: &mut Tx) {
        let front = self.front.clone();
        self.show(&front);
        if !self.takes_links() {
            match self.parked.iter().find(|(_, w)| w.takes_links()).map(|(k, _)| k.clone()) {
                Some(key) => self.front = key,
                None => self.open_window(Start::New, tx),
            }
            let front = self.front.clone();
            self.show(&front);
        }
    }

    /// Whether macOS opens web links in this app; asked anew every few seconds, since the answer
    /// changes outside Tarn.
    pub fn check_default_browser(&mut self) -> bool {
        if self.default_browser.is_some_and(|(_, at)| at.elapsed() < ASK_EVERY) {
            return false;
        }
        let is = crate::native::is_default_browser();
        self.default_browser.replace((is, Instant::now())).is_none_or(|(was, _)| was != is)
    }

    /// Asks macOS to open web links here; macOS asks the user before it changes anything.
    pub fn become_default_browser(&mut self) {
        if crate::native::is_default_browser() {
            return self.show_toast("Tarn is your default browser");
        }
        crate::native::make_default_browser();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_link_from_another_app_opens_as_a_link_and_loopback_on_this_computer() {
        let mut s = fresh();
        s.set_switch(prefs::MINI_WINDOW, false);
        open_url(&mut s, "https://a.test/", &mut Tx::default());
        let key = s.model.active.unwrap();
        assert_eq!((s.tab(key).unwrap().host.as_str(), browser_core::tabs::link_opener(&s.core, key)), ("a.test", Some(None)));
        open_url(&mut s, "http://localhost:3000/", &mut Tx::default());
        let (key, address) = (s.model.active.unwrap(), url::Url::parse("http://localhost:3000/").unwrap());
        assert!(s.word(key, &address) == Some(OpenedAnyway::this_computer()) && s.live[&key].typed.is_some());
        for refused in ["file:///etc/passwd", "javascript:alert(1)"] {
            open_url(&mut s, refused, &mut Tx::default());
        }
        assert_eq!(s.current().tabs.len(), 2);
    }

    #[test]
    fn a_mini_window_opens_a_loopback_link_only_as_the_setting_allows() {
        for (address, allowed, opens) in [
            ("http://127.0.0.1:3000/", true, true),
            ("http://localhost:3000/", true, true),
            ("http://127.0.0.1:3000/", false, false),
            ("http://192.168.1.1/", true, false),
            ("https://a.test/", true, false),
        ] {
            let mut s = fresh();
            s.set_switch(prefs::MINI_WINDOW, true);
            s.set_switch(prefs::LOCALHOST_FROM_APPS, allowed);
            open_url(&mut s, address, &mut Tx::default());
            let (key, url) = (s.mini_tab().unwrap(), url::Url::parse(address).unwrap());
            assert_eq!(s.word(key, &url), opens.then(OpenedAnyway::this_computer), "{address} allowed {allowed}");
            assert!(tabs::link_opener(&s.core, key) == Some(None), "its hops are a link's");
        }
    }

    #[test]
    fn a_loopback_link_opens_on_this_computer_until_its_page_shows() {
        let address = url::Url::parse("http://localhost:3000/").unwrap();
        let word = Some(OpenedAnyway::this_computer());
        for mini in [false, true] {
            let mut s = fresh();
            s.set_switch(prefs::MINI_WINDOW, mini);
            open_url(&mut s, address.as_str(), &mut Tx::default());
            if let Some(window) = s.mini_window().map(str::to_owned) {
                s.show(&window);
            }
            let key = s.model.active.unwrap();
            crate::web::kit_event(&mut s, key, engine::Event::Failed { url: Some(address.clone()), code: -1004, message: "No answer".into() });
            assert_eq!(s.word(key, &address), word, "nothing answered yet");
            s.reload_tab(key);
            s.drop_page(key);
            assert_eq!(s.word(key, &address), word, "reloaded, or its page gone");
            s.load_past(key, &address);
            s.live.remove(&key);
            assert_eq!(s.word(key, &address), word, "past a card");
            assert!(s.word(key, &url::Url::parse("http://192.168.1.1/").unwrap()).is_none());
            s.set_switch(prefs::LOCALHOST_FROM_APPS, false);
            assert!(s.word(key, &address).is_none(), "the setting goes for it too");
            s.set_switch(prefs::LOCALHOST_FROM_APPS, true);
            crate::web::tests_commit(&mut s, key, address.as_str());
            assert!(s.word(key, &address).is_none() && tabs::link_opener(&s.core, key).is_none(), "shown, it is a page of its own");
        }
    }

    #[test]
    fn an_address_of_the_command_line_does_not_open_again_as_a_link() {
        let mut s = fresh();
        let launched = |at| vec![("http://localhost:3000/".to_owned(), at)];
        s.launched = launched(Instant::now());
        s.new_tab("http://localhost:3000/");
        open_url(&mut s, "http://localhost:3000", &mut Tx::default());
        assert!(s.current().tabs.len() == 1 && s.mini_window().is_none());
        open_url(&mut s, "http://localhost:3000", &mut Tx::default());
        assert!(s.mini_window().is_some(), "a later one is another app's");
        let mut s = fresh();
        s.launched = launched(Instant::now().checked_sub(LAUNCH_LINKS).unwrap());
        open_url(&mut s, "http://localhost:3000", &mut Tx::default());
        assert!(s.mini_window().is_some(), "also when the launch handed none over");
    }

    #[test]
    fn a_second_link_opens_as_a_tab_while_a_mini_window_shows() {
        let mut s = fresh();
        for host in ["a.test", "b.test"] {
            open_url(&mut s, &format!("https://{host}/"), &mut Tx::default());
        }
        assert!(s.mini_window().is_some());
        assert_eq!(s.current().tabs.iter().map(|t| t.host.as_str()).collect::<Vec<_>>(), ["b.test"]);
    }

    #[test]
    fn a_window_action_of_a_later_launch_opens_a_private_or_a_burner_window() {
        let mut s = fresh();
        let launch = |s: &mut State, args: &[&str]| {
            let before = s.parked.len();
            open_args(s, rune::LaunchArgs::new(args.iter().map(Into::into).collect(), None), &mut Tx::default());
            let front = s.front.clone();
            (s.parked.len() > before).then(|| s.parked.get(&front).map(|w| (w.model.private(), w.model.burner_shown())).unwrap())
        };
        assert_eq!(launch(&mut s, &["--private-window"]), Some((true, false)));
        assert_eq!(launch(&mut s, &["--burner-window"]).map(|(_, burner)| burner), Some(true));
        for other in [&[][..], &["--private-window", "https://a.test/"], &["https://a.test/"], &["--settings"]] {
            assert_eq!(launch(&mut s, other), None, "{other:?}");
        }
        for _ in 0..20 {
            launch(&mut s, &["--private-window"]);
        }
        assert_eq!(s.parked.len(), incoming::MAX_INCOMING, "a flood stops");
    }

    #[test]
    fn a_later_launch_without_a_link_opens_a_closed_window_again() {
        let mut s = fresh();
        for (args, comes) in [(&[][..], true), (&["--settings"], true), (&["a.test"], true), (&["https://a.test/"], false), (&["FILE:///a.html"], false)] {
            s.open = false;
            open_args(&mut s, rune::LaunchArgs::new(args.iter().map(Into::into).collect(), None), &mut Tx::default());
            assert_eq!(s.open, comes, "{args:?}: a link comes on its own");
        }
    }

    #[test]
    fn the_first_launch_opens_the_window_it_asked_for() {
        for (mode, burner) in [(WindowMode::Private, false), (WindowMode::Burner, true)] {
            let mut s = fresh();
            s.launch_asked(mode);
            assert!(s.model.private() && s.model.burner_shown() == burner && s.launch_window.is_none());

            let mut s = fresh();
            let space = s.model.current_space().map(|space| (space.private, space.space.id));
            s.model.confined = space;
            s.launch_asked(mode);
            s.restore_windows(&mut Tx::default());
            assert!(!s.model.private() && s.model.confined == space, "a temporary space stays as it was");
            let front = s.front.clone();
            let asked = s.parked.get(&front).unwrap();
            assert!(asked.model.private() && asked.model.burner_shown() == burner);

            let mut s = fresh();
            s.restore.push(store::SavedWindow::default());
            s.launch_asked(mode);
            s.restore_windows(&mut Tx::default());
            assert_eq!(s.parked.len(), 2, "beside the windows of the last run");
            let front = s.front.clone();
            let asked = s.parked.get(&front).unwrap();
            assert!(asked.model.private() && asked.model.burner_shown() == burner, "and in front of them");
        }
    }

    #[test]
    fn a_flood_of_links_stops() {
        let mut s = fresh();
        s.set_switch(prefs::MINI_WINDOW, false);
        for n in 0..20 {
            open_url(&mut s, &format!("https://{n}.test/"), &mut Tx::default());
        }
        assert_eq!(s.current().tabs.len(), incoming::MAX_INCOMING);
    }

    #[test]
    fn a_link_never_lands_in_a_burner_and_reopens_a_closed_window() {
        let mut s = fresh();
        s.set_switch(prefs::MINI_WINDOW, false);
        s.open_window(Start::Burner, &mut Tx::default());
        open_url(&mut s, "https://a.test/", &mut Tx::default());
        assert!(!s.model.burner_shown() && s.current().tabs.len() == 1);
        let mut s = fresh();
        s.set_switch(prefs::MINI_WINDOW, false);
        windows::closed(&mut s, &mut Tx::default());
        open_url(&mut s, "https://a.test/", &mut Tx::default());
        assert!(s.open && s.active_tab().is_some_and(|t| t.host == "a.test"));
    }
}
