// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A page on screen that no longer answers: the shell says so and offers to wait or to load it anew.

use std::time::{Duration, Instant};

use engine::lifecycle::{Hang, next_ping_check, waits_on_dialog};

use super::*;
use crate::native;

#[derive(Default)]
pub struct Hung {
    hang: Hang<TabKey>,
    next: Option<Instant>,
    shown: bool,
}

impl State {
    pub fn page_hangs(&self) -> bool {
        self.hung.hang.hung_on(self.model.active, Instant::now())
    }

    /// Asks the shown page every so often whether it still answers. True when a redraw is due, and
    /// when to look again.
    pub fn poll_hang(&mut self) -> (bool, Duration) {
        let now = Instant::now();
        let next = match self.hung.next.filter(|at| *at > now) {
            Some(at) => at,
            None => {
                let (idle, active) = (native::input_idle(), native::app_active());
                let page = self.model.active.filter(|k| active && self.pages.contains_key(k));
                if let Some(key) = self.due_ping(page, now, idle)
                    && let Some(page) = self.pages.get(&key)
                {
                    page.ping(&self.engine, key);
                }
                now + next_ping_check(idle, active, self.hung.hang.awaiting())
            }
        };
        self.hung.next = Some(next);
        let hangs = self.page_hangs();
        (std::mem::replace(&mut self.hung.shown, hangs) != hangs, next.saturating_duration_since(now))
    }

    fn due_ping(&mut self, page: Option<TabKey>, now: Instant, idle: Duration) -> Option<TabKey> {
        let asks = |k: &TabKey| self.live.get(k).is_some_and(|l| waits_on_dialog(l.safety.kinds()));
        let Some(key) = page.filter(|k| !asks(k)) else {
            self.hung.hang.forget();
            return None;
        };
        self.hung.hang.ping_while_used(key, now, idle).then_some(key)
    }

    /// Another page comes in the tab: an answer the one before still owes says nothing about it.
    pub fn load_starts(&mut self, key: TabKey) {
        if self.model.active == Some(key) {
            self.hung.hang.forget();
        }
    }

    pub fn page_answered(&mut self, key: TabKey) {
        self.hung.hang.answered(key);
    }

    pub fn wait_for_page(&mut self) {
        self.hung.hang.wait(Instant::now());
    }

    /// A sample for the headless `--snap` scenes.
    pub fn demo_hang(&mut self) {
        self.demo_tabs();
        if let Some(key) = self.model.active {
            self.hung.hang.ping(key, Instant::now() - engine::lifecycle::HANG_AFTER);
            self.hung.next = Some(Instant::now() + engine::lifecycle::HANG_AFTER);
        }
    }

    /// Loads a page that hangs in a new view, which may get a process of its own.
    pub fn reload_hung(&mut self) {
        let Some(key) = self.model.active.filter(|_| !self.guarded()) else { return };
        self.hung.hang.forget();
        self.drop_page(key);
        self.sync();
    }
}

#[cfg(test)]
mod tests {
    use engine::PromptKind;
    use engine::lifecycle::HANG_AFTER;

    use super::*;
    use crate::state::tests::fresh;

    const USED: Duration = Duration::ZERO;

    #[test]
    fn a_page_that_stays_silent_is_offered_to_wait_or_reload_until_it_answers() {
        let mut s = fresh();
        s.demo_tabs();
        let key = s.model.active;
        let long_ago = Instant::now() - HANG_AFTER;
        assert_eq!(s.due_ping(key, long_ago, USED), key);
        assert!(s.page_hangs());
        s.wait_for_page();
        assert!(!s.page_hangs(), "it gets the same time again");
        s.hung = Hung::default();
        s.due_ping(key, long_ago, USED);
        s.page_answered(key.unwrap());
        assert!(!s.page_hangs());
        s.due_ping(key, long_ago, USED);
        s.model.active = s.model.ephemeral_keys().into_iter().find(|k| Some(*k) != key);
        assert!(!s.page_hangs(), "another tab is on screen");
        s.model.active = key;
        s.reload_hung();
        assert!(s.page_hangs(), "a click meant for the page must not lose what was typed in it");
        s.tests_settle();
        s.reload_hung();
        assert!(!s.page_hangs());
    }

    #[test]
    fn a_new_page_does_not_answer_for_the_one_before() {
        let mut s = fresh();
        s.demo_tabs();
        let key = s.model.active.unwrap();
        let long_ago = Instant::now() - HANG_AFTER;
        s.due_ping(Some(key), long_ago, USED);
        s.load_in(key, "https://b.test/");
        assert!(!s.page_hangs(), "the user went on");
        s.due_ping(Some(key), long_ago, USED);
        crate::web::tests_commit(&mut s, key, "https://c.test/");
        assert!(!s.page_hangs(), "the page went on by itself, so it is alive");
    }

    #[test]
    fn an_address_typed_over_a_page_that_stays_silent_opens_with_reload() {
        let mut s = fresh();
        s.demo_tabs();
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.load_in(key, "https://typed.test/");
        assert_eq!(s.due_ping(Some(key), Instant::now() - HANG_AFTER, USED), Some(key), "it is asked while the address waits");
        assert!(s.page_hangs());
        s.tests_settle();
        s.reload_hung();
        assert!(!s.pages.contains_key(&key), "the page is made anew");
        assert_eq!(s.model.tab(key).unwrap().url, "https://typed.test/", "from the typed address");
        assert_eq!(s.core.store(key.private).interaction_state(key.id).unwrap(), None);
    }

    #[test]
    fn a_page_that_waits_for_its_own_question_does_not_hang() {
        let mut s = fresh();
        s.demo_prompt(PromptKind::Alert);
        let key = s.model.active;
        s.hung.hang.ping(key.unwrap(), Instant::now() - HANG_AFTER);
        assert!(s.page_hangs());
        assert_eq!(s.due_ping(key, Instant::now(), USED), None);
        assert!(!s.page_hangs());
    }
}
