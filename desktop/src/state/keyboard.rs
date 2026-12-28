// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the page in front gets the keyboard back, so that space and the arrows scroll it: after a
//! tab is shown or its page opens, after a field over the page closes, and after a load the user
//! started in the page.

use std::time::{Duration, Instant};

use super::{Overlay, State, TabKey};

/// About a frame: what closed is out of the window by then, and the page shown is in it.
const DRAWN: Duration = Duration::from_millis(16);

/// Where the user types beside the page, or a command just sent them: the page leaves these the keyboard.
const BESIDE: [&str; 5] = ["easel-note", "mark-name", "meet-field", "site-css", "site-script"];

/// The same in the assistant's panel, which is still drawn for a moment as it closes.
const ASSISTANT: [&str; 3] = ["assistant-input", "assistant-voice", "chat-title"];

/// The elements a WebKit page's own view shows in, each with the tab's id.
const HOSTS: [&str; 4] = ["page", "page-bed", "page-view", "pane-bed"];

/// A page the shell gave the keyboard. Rune only learns of a click into it, so what takes the
/// keyboard next has to get it from the shell too.
struct Given {
    key: TabKey,
    /// What Rune had focused until then and lets go of with its next frame.
    before: Option<String>,
}

impl Given {
    /// Whether another control has focus since.
    fn ends(&mut self, focused: Option<&str>) -> bool {
        if self.before.as_deref() != focused {
            self.before = None;
        }
        focused.is_some() && self.before.is_none()
    }
}

#[derive(Default)]
pub struct PageKeys {
    given: Option<Given>,
    wanted: Option<Wanted>,
    /// The page gets the keyboard once nothing covers it: a field over it was open, or it had the
    /// keyboard before.
    field: bool,
    /// The page that had the keyboard at the last poll.
    had: Option<TabKey>,
    text: Option<Text>,
}

/// Text for the field a page has its caret in, typed once the page has the keyboard.
struct Text {
    key: TabKey,
    url: String,
    text: String,
    done: Box<dyn Fn(String)>,
}

struct Wanted {
    since: Instant,
    /// Nothing has the keyboard until the page can take it.
    blurred: bool,
}

impl State {
    pub fn want_page_keys(&mut self) {
        self.page_keys.wanted = Some(Wanted { since: Instant::now(), blurred: false });
    }

    /// A field beside the page opens for typing: neither the page nor the new tab page's field is next.
    pub fn keys_go_beside(&mut self) {
        self.page_keys.field = false;
        self.start.focused = false;
    }

    /// What the user typed in closed: the page gets the keyboard, or the new tab page's field.
    pub fn give_keys_back(&mut self) {
        if self.on_start_page() {
            self.start.focused = true;
        } else {
            self.want_page_keys();
        }
    }

    /// Closes a card with nothing else opening: the new tab page's field takes the typing again.
    pub fn leave_card(&mut self, card: Overlay) {
        self.close_overlay(card);
        if self.on_start_page() && self.library.shelf.is_none() {
            self.start.focused = true;
        }
    }

    /// A menu the pointer opened: the page is next once it closes, unless the user types beside it.
    pub fn keys_after_menu(&mut self, focused: Option<&str>) {
        self.page_keys.field |= !focused.is_some_and(|f| self.beside(f));
    }

    fn beside(&self, focused: &str) -> bool {
        BESIDE.contains(&focused) || self.assistant.open && ASSISTANT.contains(&focused)
    }

    /// The user sent the keyboard elsewhere.
    pub fn leave_page_keys(&mut self) {
        self.page_keys = PageKeys { given: self.page_keys.given.take(), ..Default::default() };
    }

    /// The page the user looks at: a link's peek, else the active tab's.
    pub fn page_in_front(&self) -> Option<TabKey> {
        match self.shown_peek() {
            Some(peek) => self.auth().is_none().then_some(peek.key),
            None => self.model.active,
        }
    }

    /// A click in `key`'s page closes what a press beside it closes; the shell's canvas, where
    /// those listen, does not hear it.
    pub fn page_pressed(&mut self, key: TabKey) {
        if !self.peeks(key) {
            self.leave_peek();
            self.focus_pane(key);
        }
        for overlay in [Overlay::Menu, Overlay::Space, Overlay::SiteCard, Overlay::Address, Overlay::Command, Overlay::Style] {
            if self.shows(overlay) {
                self.close_overlay(overlay);
                self.want_page_keys();
            }
        }
    }

    /// Types `text` into the page's focused field; `done` hears "1" when it did.
    pub fn type_in_page(&mut self, key: TabKey, text: String, done: impl Fn(String) + 'static) {
        let Some(url) = self.model.tab(key).map(|t| t.url.clone()) else { return };
        match self.pages.get(&key).map(|page| (page.osr(), page.webkit())) {
            Some((Some(v), _)) => v.insert_text(&text, done),
            Some((_, Some(_))) => {
                self.want_page_keys();
                self.page_keys.text = Some(Text { key, url, text, done: Box::new(done) });
            }
            _ => {}
        }
    }

    fn type_text(&self, Text { key, url, text, done }: Text) {
        let there = self.page_keys.had == Some(key) && self.model.tab(key).is_some_and(|t| t.url == url);
        match self.pages.get(&key).filter(|_| there).and_then(|page| page.webkit()) {
            Some(v) => v.insert_text(&text, done),
            None => done(String::new()),
        }
    }

    /// Takes the keyboard from the page the shell gave it to, for what the user types in now.
    fn take_keys_back(&mut self, covered: bool, focused: Option<&str>) {
        let Some(given) = &mut self.page_keys.given else { return };
        let page = focused.is_some_and(|f| HOSTS.iter().any(|host| f == format!("{host}-{}", crate::views::key_id(given.key))));
        let ends = covered || !page && given.ends(focused);
        let view = self.pages.get(&given.key).and_then(|p| p.hosted());
        if !ends {
            if self.page_keys.wanted.is_none() && view.is_some_and(|v| v.keys_adrift()) {
                self.want_page_keys();
            }
            return;
        }
        self.page_keys.given = None;
        if let Some(view) = view {
            view.unfocus();
        }
    }

    /// Whether something open keeps the keyboard from the page.
    fn page_keys_covered(&self) -> bool {
        let types = self.page_keys.text.is_some();
        self.top_overlay().is_some_and(|o| !types || o != Overlay::Find)
            || self.bar.rename.is_some()
            || self.front_prompt().is_some()
            || self.tools.deck.is_some()
            || self.page_replaced()
    }

    /// Whether what has focus beside the page is nothing, or a control only clicked: no field, and none reached by key.
    pub fn keys_rest(&self, tx: &rune::Tx) -> bool {
        tx.focused().is_none_or(|f| !tx.text_focused() && !tx.focus_visible() && !self.beside(f))
    }

    /// Whether the page is next for the keyboard. No other control may get it then: Rune would pick
    /// the page's own view as well, and enter it at its first field.
    pub fn page_takes_keys(&self) -> bool {
        self.page_in_front().is_some() && (self.page_keys.wanted.is_some() || self.page_keys.field) && !self.page_keys_covered()
    }

    pub fn poll_page_keys(&mut self, tx: &mut rune::Tx) {
        let key = self.page_in_front();
        let field = [Overlay::Address, Overlay::Command, Overlay::Switcher, Overlay::Find].into_iter().any(|o| self.shows(o));
        let types = self.page_keys.text.is_some();
        let covered = self.page_keys_covered();
        self.take_keys_back(covered, tx.focused());
        let left = key.is_some_and(|k| self.page_keys.had == Some(k) && !self.page_usable(k));
        // A click beside the page took the keyboard from it, and nobody types there: a load gives it back.
        let idle = !self.extension_popup_shows()
            && self.keys_rest(tx)
            && key.filter(|k| self.live.get(k).is_some_and(|l| l.loading)).and_then(|k| self.pages.get(&k)?.webkit()).is_some_and(|v| !v.focused());
        if self.page_keys.wanted.is_none() && !covered && (left || idle || self.page_keys.field) {
            self.want_page_keys();
            self.start.focused |= self.on_start_page() && !tx.focused().is_some_and(|f| self.beside(f));
        }
        self.page_keys.field = field || covered && (self.page_keys.field || self.page_keys.had.is_some());
        self.page_keys.had = key.filter(|k| crate::views::page_has_keys(self, *k, tx));
        if types {
            tx.wake_after(DRAWN);
        }
        if self.page_keys.wanted.is_none()
            && let Some(text) = self.page_keys.text.take()
        {
            self.type_text(text);
        }
        if covered && self.page_keys.wanted.is_some() {
            return self.want_page_keys();
        }
        let Some(Wanted { since, blurred }) = self.page_keys.wanted.take() else { return };
        let Some(key) = key.filter(|k| self.library.shelf.is_none() && !self.stands_in(*k)) else { return };
        if let Some(rest) = DRAWN.checked_sub(since.elapsed()) {
            self.page_keys.wanted = Some(Wanted { since, blurred });
            return tx.wake_after(rest);
        }
        if tx.focused().is_some_and(|focused| blurred || !types && self.beside(focused)) {
            return;
        }
        let shown = self.pages.get(&key).is_some_and(|p| p.opened() && p.slot().is_none_or(|s| s.in_window()));
        if shown && self.page_usable(key) {
            if self.pages[&key].hosted().is_some_and(|v| !v.focused()) {
                self.page_keys.given = Some(Given { key, before: tx.focused().map(str::to_owned) });
                tx.blur();
            }
            return crate::views::focus_page(self, key, tx);
        }
        self.page_keys.wanted = Some(Wanted { since: if blurred { since } else { Instant::now() }, blurred: true });
        if !blurred {
            tx.blur();
            tx.wake_after(DRAWN);
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::Tx;

    use super::*;
    use crate::menus;
    use crate::state::tests::fresh;

    #[test]
    fn a_click_in_the_page_closes_what_floats_over_it() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        menus::open(&mut s, &mut tx, "profile", rune::Side::Top, rune::Align::Start, 200.0, Vec::new(), |_, _, _| {});
        s.leave_page_keys();
        s.page_pressed(key);
        assert!(s.menu.is_none() && s.page_keys.wanted.is_some());
        s.open_command();
        s.page_pressed(key);
        assert!(s.command.is_none());
        s.edit_address();
        s.page_pressed(key);
        assert!(s.address.is_none());
        s.find = Some(rune::TextEdit::new("tea"));
        s.leave_page_keys();
        s.page_pressed(key);
        assert!(s.find.is_some() && s.page_keys.wanted.is_none(), "the find bar stays, as beside a press in the shell");
    }

    #[test]
    fn the_keyboard_comes_back_from_the_page_for_what_takes_it_next() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let bed = format!("page-bed-{}", crate::views::key_id(key));
        let mut given = |covered: bool, before: Option<&str>, focused: &[Option<&str>]| {
            s.page_keys.given = Some(Given { key, before: before.map(str::to_owned) });
            focused.iter().for_each(|f| s.take_keys_back(covered, *f));
            s.page_keys.given.is_some()
        };
        assert!(given(false, None, &[None]));
        assert!(!given(true, None, &[None]), "a field over the page");
        assert!(!given(false, None, &[Some("assistant-input")]));
        assert!(given(false, None, &[Some(&bed)]), "a click into the page itself");
        assert!(given(false, Some("new-tab"), &[Some("new-tab"), None]), "what lets go of it with the next frame");
        assert!(!given(false, Some("new-tab"), &[Some("new-tab"), None, Some("new-tab")]));
        s.page_keys.given = Some(Given { key, before: None });
        s.leave_page_keys();
        assert!(s.page_keys.given.is_some(), "F6 still has to take it");
    }

    #[test]
    fn a_page_that_had_the_keyboard_gets_it_back_from_a_card_or_a_name() {
        type Step = fn(&mut State);
        let card: [Step; 2] = [|s| s.edit_space(crate::keys::Command::EditSpace), |s| s.editor = None];
        let name: [Step; 2] = [|s| s.begin_rename(crate::state::sidebar::Subject::Tab(s.model.active.unwrap())), State::end_rename];
        for ([open, close], had) in [(card, false), (card, true), (name, false), (name, true)] {
            let (mut s, mut tx) = (fresh(), Tx::default());
            s.new_tab("https://a.test/");
            s.leave_page_keys();
            s.page_keys.had = s.model.active.filter(|_| had);
            open(&mut s);
            s.poll_page_keys(&mut tx);
            assert!(s.page_keys.wanted.is_none() && !s.page_takes_keys(), "not while it is open");
            close(&mut s);
            assert_eq!(s.page_takes_keys(), had);
            s.poll_page_keys(&mut tx);
            assert_eq!(s.page_keys.wanted.is_some(), had);
        }
    }

    #[test]
    fn the_assistant_asked_for_in_the_command_bar_takes_the_keyboard_from_the_new_tab_page() {
        let (mut s, mut tx) = (fresh(), rune::Tx::default());
        s.focus_start();
        s.open_command();
        s.poll_page_keys(&mut tx);
        s.command = None;
        s.show_assistant(true);
        for _ in 0..3 {
            s.poll_page_keys(&mut tx);
            assert!(!s.start.focused && s.page_keys.wanted.is_none());
        }
    }

    #[test]
    fn the_assistant_gives_the_keyboard_back_as_it_closes() {
        let mut s = fresh();
        s.show_assistant(true);
        s.start.focused = false;
        s.show_assistant(false);
        assert!(s.start.focused);
        s.new_tab("https://a.test/");
        s.show_assistant(true);
        s.leave_page_keys();
        s.show_assistant(false);
        assert!(s.page_takes_keys());
        s.leave_page_keys();
        s.show_assistant(false);
        assert!(!s.page_takes_keys(), "it was closed already");
    }

    #[test]
    fn the_page_is_next_for_the_keyboard_once_a_field_over_it_closed() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        assert!(s.page_keys.wanted.is_some(), "a tab shown");
        s.leave_page_keys();
        s.poll_page_keys(&mut tx);
        assert!(s.page_keys.wanted.is_none(), "nothing changed");
        s.open_command();
        s.poll_page_keys(&mut tx);
        assert!(s.page_keys.wanted.is_none(), "not while the field is open");
        s.command = None;
        s.poll_page_keys(&mut tx);
        assert!(s.page_keys.wanted.as_ref().is_some_and(|w| !w.blurred));
        std::thread::sleep(DRAWN);
        s.poll_page_keys(&mut tx);
        assert!(s.page_keys.wanted.as_ref().is_some_and(|w| w.blurred), "no other control gets it while the page loads");

        let said = std::rc::Rc::new(std::cell::RefCell::new(None));
        let (key, heard) = (s.model.active.unwrap(), said.clone());
        let done = Box::new(move |answer: String| drop(heard.replace(Some(answer))));
        s.want_page_keys();
        s.page_keys.text = Some(Text { key, url: "https://a.test/".into(), text: "tea".into(), done });
        s.poll_page_keys(&mut tx);
        assert!(said.borrow().is_none(), "nothing is typed before the page has the keyboard");
        s.page_keys.wanted = None;
        s.poll_page_keys(&mut tx);
        assert_eq!(said.borrow().as_deref(), Some(""), "a page that never got it says so");

        s.model.active = None;
        s.want_page_keys();
        s.poll_page_keys(&mut tx);
        assert!(s.page_keys.wanted.is_none(), "the new tab page has no page");
    }
}
