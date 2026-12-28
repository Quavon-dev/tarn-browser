// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The message at the bottom of the card: one at a time, with at most one thing to do about it.
//! A passing one runs down only while the pointer is off it; one held stays until dismissed.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::toast::{ACTION_TIME, Countdown, TOAST_TIME, Tone};
use rune::{Align, El, Side, Tx, col, el, row, text};
use store::Id;

use crate::design::{radius, size, space, text as type_};
use crate::icons::glyph;
use crate::state::State;

type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

pub struct Toast {
    pub text: String,
    action: Option<(&'static str, Act)>,
    /// `None` for one held until dismissed.
    left: Option<Countdown>,
    warns: bool,
    asks_level: bool,
    /// The profile, extension and id of the notification it shows.
    notification: Option<(Id, String, String)>,
    /// Its time stands still while a page in full screen hides it.
    hidden: bool,
    drawn: Cell<bool>,
}

impl Toast {
    fn new(text: impl Into<String>, action: Option<(&'static str, Act)>) -> Toast {
        let lasts = if action.is_some() { ACTION_TIME } else { TOAST_TIME };
        let left = Some(Countdown::start(lasts, Instant::now()));
        Toast { text: text.into(), action, left, warns: false, asks_level: false, notification: None, hidden: false, drawn: Cell::new(false) }
    }

    pub fn drawn(&self) -> bool {
        self.drawn.get()
    }

    pub fn warns(&self) -> bool {
        self.warns || (self.left.is_none() && self.action.is_none())
    }
}

impl Toast {
    /// What its button does.
    pub fn action(self) -> Option<Act> {
        self.action.map(|(_, act)| act)
    }

    /// Its button and what it is about, as the command that presses it is called.
    pub fn names_action(&self) -> Option<String> {
        self.action.as_ref().map(|(label, _)| format!("{label} — {}", self.text))
    }
}

impl State {
    /// The message of the window whose turn it is; Settings has its own beside the browser window's.
    pub fn toast_slot(&mut self) -> &mut Option<Toast> {
        if self.in_settings { &mut self.settings_toast } else { &mut self.toast }
    }

    pub fn settings_open(&self) -> bool {
        self.settings_window.as_ref().is_some_and(|w| !w.is_closed())
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        *self.toast_slot() = Some(Toast::new(text, None));
    }

    /// A failure worth a look, which passes like any message.
    pub fn warn(&mut self, text: impl Into<String>) {
        self.tell(Tone::Warning, text);
    }

    /// A failure that stays until dismissed.
    pub fn hold_warning(&mut self, text: impl Into<String>) {
        self.warn(text);
        self.hold_toast();
    }

    pub fn tell(&mut self, tone: Tone, text: impl Into<String>) {
        self.show_toast(text);
        self.tint_toast(tone);
    }

    /// Gives the message shown the look of `tone`.
    pub fn tint_toast(&mut self, tone: Tone) {
        if let Some(t) = self.toast_slot() {
            t.warns = tone == Tone::Warning;
        }
    }

    /// A message with a button, such as Undo.
    pub fn offer(&mut self, text: impl Into<String>, label: &'static str, act: impl Fn(&mut State, &mut Tx) + 'static) {
        *self.toast_slot() = Some(Toast::new(text, Some((label, Rc::new(act)))));
    }

    /// Names the keys of `c` after it ran from the command bar, as often as the profile allows.
    pub fn offer_hint(&mut self, c: crate::keys::Command, now: i64) {
        if self.toast_slot().is_some() {
            return;
        }
        let typing = self.command.is_some() || self.address.is_some() || self.find.is_some() || self.start.focused || self.bar.rename.is_some();
        let keys = self.bindings.get(c).map(crate::keys::label).unwrap_or_default();
        let title = crate::keys::spec(c).title.trim_end_matches('…');
        if let Some(text) = self.core.feature_hint(self.model.profile(), title, &keys, now, typing) {
            self.show_toast(text);
        }
    }

    pub fn press_toast(&mut self, tx: &mut Tx) {
        if self.toast.as_ref().is_some_and(|t| t.action.is_some())
            && let Some(act) = self.toast.take().and_then(Toast::action)
        {
            act(self, tx);
        }
    }

    /// Makes the message shown wait until it is dismissed.
    pub fn hold_toast(&mut self) {
        if let Some(t) = self.toast_slot() {
            t.left = None;
        }
    }

    pub fn ask_level(&mut self, question: String, label: &'static str, act: impl Fn(&mut State, &mut Tx) + 'static) {
        self.offer(question, label, act);
        self.hold_toast();
        if let Some(t) = self.toast_slot() {
            t.asks_level = true;
            t.warns = true;
        }
    }

    /// Names the notification the message shown is, so that its extension can take it back.
    pub fn mark_notification(&mut self, of: (Id, String, String)) {
        if let Some(t) = self.toast_slot() {
            t.notification = Some(of);
        }
    }

    pub fn withdraw_notification(&mut self, of: &(Id, String, String)) {
        let is = |t: &mut Toast| t.notification.as_ref() == Some(of);
        self.settings_toast.take_if(is);
        self.each_window(|s| drop(s.toast.take_if(is)));
    }

    pub fn drop_level_question(&mut self) -> bool {
        self.toast.take_if(|t| t.asks_level).is_some()
    }

    /// Takes the message away once its time is up; how long until then otherwise.
    pub fn expire_toast(&mut self) -> Option<Duration> {
        let hidden = !self.in_settings && self.covered_by_page();
        let toast = self.toast_slot().as_mut()?;
        if let Some(left) = &mut toast.left {
            if hidden && left.running() {
                left.hold(Instant::now());
                toast.hidden = true;
            } else if !hidden && std::mem::take(&mut toast.hidden) {
                left.resume(Instant::now());
            }
        }
        let left = toast.left.filter(Countdown::running)?.left(Instant::now());
        if left.is_zero() {
            *self.toast_slot() = None;
        }
        Some(left)
    }
}

pub fn view(s: &State, toast: Option<&Toast>) -> Option<El> {
    let t = toast?;
    t.drawn.set(true);
    let p = &s.secure_palette();
    let mut card = row()
        .key("toast")
        .role("status")
        .label(t.text.clone())
        .min_h(36.0)
        .max_w(520.0)
        .shrink()
        .min_w(0.0)
        .pl(space::S6)
        .pr(if t.action.is_some() || t.left.is_none() { space::S2 } else { space::S6 })
        .py(if t.asks_level { space::S5 } else { space::S2 })
        .gap(space::S4)
        .radius(18.0)
        .center_y()
        .fill(p.float)
        .border(1.0, p.card_edge)
        .shadow(6.0, 20.0, p.shadow)
        .transition(crate::menus::pop(Side::Top, Align::Center))
        .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| {
            if let Some(left) = s.toast_slot().as_mut().and_then(|t| t.left.as_mut()) {
                if inside { left.hold(Instant::now()) } else { left.resume(Instant::now()) }
            }
        });
    if t.warns() {
        card = card.child(glyph("triangle-alert", 14.0, p.danger));
    }
    let words = text(t.text.clone()).font(type_::BODY).color(p.ink).wrap().shrink().min_w(0.0);
    let action = t.action.as_ref().map(|(label, act)| {
        let act = act.clone();
        row()
            .key("toast-action")
            .role("button")
            .label(*label)
            .focusable(true)
            .h(size::BUTTON)
            .px(space::S5)
            .radius(size::BUTTON / 2.0)
            .center_y()
            .fill(p.hover)
            .hover_fill(p.press)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                *s.toast_slot() = None;
                act(s, tx);
            })
            .child(text(*label).font(type_::LABEL).color(p.accent))
    });
    card = if t.asks_level {
        card.child(col().key("toast-question").items_end().gap(space::S4).shrink().min_w(0.0).child(words).children(action))
    } else {
        card.child(words).children(action)
    };
    if t.left.is_none() {
        card = card.child(
            el().key("toast-close")
                .role("button")
                .label("Dismiss")
                .focusable(true)
                .size(size::BUTTON, size::BUTTON)
                .radius(radius::float())
                .center()
                .hover_fill(p.hover)
                .on_press(|s: &mut State| *s.toast_slot() = None)
                .child(glyph("close", 12.0, p.ink_faint)),
        );
    }
    Some(row().key("toast-place").pin(Some(0.0), None, Some(0.0), Some(space::S6)).center().child(card))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Command;

    #[test]
    fn what_is_asked_in_settings_is_answered_there_and_in_no_browser_window() {
        use crate::state::windows::{MAIN, SETTINGS, enter};
        let mut s = crate::state::tests::fresh();
        s.show_toast("2 tabs closed");
        enter(&mut s, Some(SETTINGS));
        assert!(s.settings_toast.is_none(), "a browser window's stays there");
        s.show_toast("Tarn is up to date");
        s.hold_toast();
        assert!(s.expire_toast().is_none());
        enter(&mut s, Some(MAIN));
        assert!(s.expire_toast().is_some(), "the browser window's own still runs down");
        let text = |t: &Option<Toast>| t.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        assert_eq!((text(&s.toast), text(&s.settings_toast)), ("2 tabs closed".into(), "Tarn is up to date".into()));
    }

    #[test]
    fn a_message_shows_for_five_seconds_and_one_with_a_button_for_ten() {
        let mut s = crate::state::tests::fresh();
        let mut lasts = |show: &dyn Fn(&mut State)| {
            show(&mut s);
            s.expire_toast().unwrap().as_secs_f32().ceil()
        };
        assert_eq!(lasts(&|s| s.show_toast("Copied")), 5.0);
        assert_eq!(lasts(&|s| s.warn("Not saved")), 5.0, "a warning passes too");
        assert_eq!(lasts(&|s| s.offer("Closed", "Undo", |_, _| {})), 10.0);
    }

    #[test]
    fn a_failure_warns_and_stays_where_it_must_be_seen() {
        use crate::tools::Answer;
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let (key, asked) = s.asked().unwrap();
        let mut said = |fail: &dyn Fn(&mut State)| {
            s.toast = None;
            fail(&mut s);
            let held = s.expire_toast().is_none();
            s.toast.take().map(|t| (t.warns(), held, t.text)).unwrap()
        };
        let (saved, kept) = (browser_core::toast::reading_list(true), browser_core::toast::reading_list(false));
        assert_eq!(said(&|s| s.tell(saved.0, saved.1)), (false, false, saved.1.into()));
        assert_eq!(said(&|s| s.tell(kept.0, kept.1)), (true, false, kept.1.into()), "a result the core names");
        assert_eq!(said(&|s| s.save_capture(false, crate::tools::Shot::Area, asked.clone(), None)), (true, true, "The page could not be captured".into()));
        let no_field = browser_core::snippets::NO_FIELD;
        assert_eq!(said(&|s| s.tool_answer(key, Answer::Typed(String::new()))), (true, true, no_field.into()), "a page that cannot do it");
        assert_eq!(said(&|s| s.show_toast("No open tabs")), (false, false, "No open tabs".into()));
    }

    #[test]
    fn good_news_that_stays_is_no_warning() {
        let mut s = crate::state::tests::fresh();
        s.offer("Tarn 9.9.9 is ready to install", "Restart to Update", |_, _| {});
        s.hold_toast();
        assert!(s.expire_toast().is_none());
        assert!(!s.toast.take().unwrap().warns());
        s.ask_level("Lower the level?".into(), "Lower", |_, _| {});
        assert!(s.toast.take().unwrap().warns());
    }

    #[test]
    fn a_choice_the_store_refuses_says_so_and_never_claims_to_be_on() {
        use browser_core::prefs::{NEW_TAB_START_PAGE, not_saved};
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        let space = s.model.current_space().unwrap().space.id;
        let was = NEW_TAB_START_PAGE.on(&s.core.disk);
        let writer = store::Store::open(dir.path()).unwrap();
        let mut said = Vec::new();
        writer
            .batch(|w| {
                w.set_setting("held", "on")?;
                for change in [|s: &mut State, _| s.flip(NEW_TAB_START_PAGE, "Start page"), |s: &mut State, space| s.route_site("a.test", Some(space))] {
                    change(&mut s, space);
                    said.extend(s.toast.take().map(|t| (t.warns(), t.text)));
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(said, [(true, not_saved(NEW_TAB_START_PAGE.key)), (true, "Tarn could not save this rule".into())]);
        assert_eq!(NEW_TAB_START_PAGE.on(&s.core.disk), was);
    }

    #[test]
    fn a_tip_names_the_shortcut_only_when_it_disturbs_nothing() {
        let mut s = crate::state::tests::fresh();
        let later = browser_core::now() + 2 * browser_core::hints::FIRST_DAY;
        let tip = |s: &mut State, c, now| {
            s.offer_hint(c, now);
            s.toast.take().map(|t| t.text)
        };
        s.bindings.set(Command::Reload, "mod+shift+e");
        assert_eq!(tip(&mut s, Command::Reload, later), None, "the start page's field has the keyboard");
        s.start.focused = false;
        assert_eq!(tip(&mut s, Command::Reload, browser_core::now()), None, "not on the first day");
        assert_eq!(tip(&mut s, Command::Themes, later), None, "no keys to name");
        s.address = Some(rune::TextEdit::new(""));
        assert_eq!(tip(&mut s, Command::Reload, later), None, "typing");
        s.address = None;
        s.show_toast("Other");
        s.offer_hint(Command::Reload, later);
        assert_eq!(s.toast.take().map(|t| t.text).as_deref(), Some("Other"));
        s.set_switch(browser_core::prefs::FEATURE_HINTS, false);
        assert_eq!(tip(&mut s, Command::Reload, later), None, "turned off");
        s.set_switch(browser_core::prefs::FEATURE_HINTS, true);
        let named = tip(&mut s, Command::Reload, later).expect("nothing in its way, at the same moment");
        assert!(named.starts_with("Reload ") && named.ends_with(&crate::keys::label("mod+shift+e")), "{named}");
        let quiet = browser_core::hints::QUIET;
        assert!(tip(&mut s, Command::Reload, later + quiet).is_some());
        s.private_space();
        s.start.focused = false;
        assert_eq!(tip(&mut s, Command::Reload, later + 2 * quiet), None, "a private space shows none");
    }
}
