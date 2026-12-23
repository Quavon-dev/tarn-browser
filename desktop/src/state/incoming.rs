//! What other apps and macOS hand to Tarn: links, space files, and whether Tarn is the default
//! browser. All of it comes from outside, so the core judges every address first.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use browser_core::{incoming, prefs, space_share};
use rune::Tx;

use super::windows::Start;
use super::*;

/// How often Settings asks macOS again who opens web links.
const ASK_EVERY: Duration = Duration::from_secs(2);

/// A link another app opened with Tarn.
pub fn open_url(s: &mut State, url: &str, tx: &mut Tx) {
    let (links, dropped) = incoming::admit_links(&mut s.incoming, Instant::now(), vec![url.to_owned()]);
    if dropped > 0 {
        return s.show_toast(incoming::dropped_notice(dropped));
    }
    let (files, links) = space_share::split_opened(links);
    if !files.is_empty() {
        return open_files(s, &files, tx);
    }
    let localhost = prefs::LOCALHOST_FROM_APPS.on(&s.core.disk);
    let peeks = incoming::in_mini_window(prefs::MINI_WINDOW.on(&s.core.disk), links.len());
    for (url, typed) in links.iter().filter_map(|l| incoming::app_link(l, localhost)) {
        s.show_link_window(tx);
        if peeks {
            s.peek_from_app(url.as_str(), typed);
            continue;
        }
        s.new_tab(url.as_str());
        if let Some(key) = s.model.active.filter(|_| !typed) {
            // Judged as a link of no page: Shield refuses it, or any hop of it, into the local network.
            let live = s.live_mut(key);
            (live.typed, live.safety.link) = (None, Some(None));
        }
    }
}

/// Space files opened from Finder or dropped on the Dock icon.
pub fn open_files(s: &mut State, paths: &[PathBuf], tx: &mut Tx) {
    s.show_link_window(tx);
    match space_share::single(paths) {
        Ok(Some(path)) => s.open_space_file(path, tx),
        Ok(None) => {}
        Err(e) => s.show_toast(e),
    }
}

impl State {
    /// Puts the browser window used last in place and in front; one that shows a burner tab or a
    /// temporary space takes no links, so another or a new one does.
    fn show_link_window(&mut self, tx: &mut Tx) {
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
        tx.focus_window(self.at.clone());
    }

    /// Whether macOS opens web links in this app; asked anew every few seconds, since the answer
    /// changes outside Tarn.
    pub fn check_default_browser(&mut self) -> bool {
        if self.default_browser.is_some_and(|(_, at)| at.elapsed() < ASK_EVERY) {
            return false;
        }
        let is = engine::is_default_browser();
        self.default_browser.replace((is, Instant::now())).is_none_or(|(was, _)| was != is)
    }

    /// Asks macOS to open web links here; macOS asks the user before it changes anything.
    pub fn become_default_browser(&mut self) {
        if engine::is_default_browser() {
            return self.show_toast("Tarn is your default browser");
        }
        engine::make_default_browser();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_link_from_another_app_opens_as_a_link_and_loopback_as_typed() {
        let mut s = fresh();
        s.set_switch(prefs::MINI_WINDOW, false);
        open_url(&mut s, "https://a.test/", &mut Tx::default());
        let key = s.model.active.unwrap();
        assert_eq!((s.tab(key).unwrap().host.as_str(), s.live[&key].safety.link.clone()), ("a.test", Some(None)));
        open_url(&mut s, "http://localhost:3000/", &mut Tx::default());
        assert!(s.live[&s.model.active.unwrap()].safety.link.is_none());
        for refused in ["file:///etc/passwd", "javascript:alert(1)"] {
            open_url(&mut s, refused, &mut Tx::default());
        }
        assert_eq!(s.current().tabs.len(), 2);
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
