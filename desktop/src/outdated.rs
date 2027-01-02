// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Going on with a Chromium past its age limit where it is the only engine (threat model S45): the
//! second question, the bar every window shows while it holds, and its end.

use std::time::{Duration, Instant};

use browser_core::staleness;
use browser_core::tabs::TabKey;
use rune::{El, col, el, row, spacer, text};
use shield::ShieldLevel;

use crate::design::{Palette, radius, space, text as type_};
use crate::icons::glyph;
use crate::safety::{Look, action, body, small};
use crate::state::{State, check_chromium};

/// How often the time left is looked at; the engine refuses requests on its own once it is over.
const LOOK: Duration = Duration::from_secs(30);
/// The bar with the line over it, while its words fit in one row.
const BAR: f32 = 41.0;

pub struct Outdated {
    /// Chromium is the only engine here; another one takes its pages over elsewhere.
    only_engine: bool,
    /// The tab that asks a second time, and since when.
    asked: Option<(TabKey, Instant)>,
    held: bool,
    in_settings: bool,
    looked: Option<Instant>,
}

impl Default for Outdated {
    fn default() -> Self {
        Self { only_engine: !crate::native::WEBKIT, asked: None, held: false, in_settings: false, looked: None }
    }
}

impl State {
    /// Whether an outdated Chromium may show `url` in this tab once the user goes on with it.
    pub fn continues_in(&self, key: TabKey, url: &str) -> bool {
        let agent = self.model.agent_profile.is_some() || self.agent_gate(key).is_some();
        let own = self.profile_of(key).and_then(|(private, id)| self.core.level(private, id, None)).unwrap_or(ShieldLevel::Lockdown);
        let level = if own == ShieldLevel::Lockdown { own } else { url::Url::parse(url).map_or(ShieldLevel::Lockdown, |url| self.url_level(key, &url)) };
        staleness::continues_in(key.private, agent, level)
    }

    /// Whether the tab says that Chromium's age closed it and the user may go on.
    pub fn offers_outdated(&self, key: TabKey) -> bool {
        self.outdated.only_engine
            && self.core.chromium_continues.get().is_none()
            && self.says_outdated(key)
            && self.model.tab(key).is_some_and(|t| self.continues_in(key, &t.url))
            && self.core.may_continue_chromium()
    }

    fn says_outdated(&self, key: TabKey) -> bool {
        let words = staleness::Staleness::Unavailable(staleness::Reason::Outdated).message();
        self.live.get(&key).and_then(|l| l.failed.as_ref()).is_some_and(|e| e.words == words)
    }

    pub fn asks_outdated(&self, key: TabKey) -> bool {
        self.outdated.asked.is_some_and(|(asked, _)| asked == key)
    }

    pub fn ask_outdated(&mut self, key: TabKey, on: bool) {
        if !on || !self.guarded() {
            self.outdated.asked = on.then(|| (key, Instant::now()));
        }
    }

    fn outdated_waits(&self) -> bool {
        self.outdated.asked.is_none_or(|(_, since)| self.waits(since))
    }

    fn continue_outdated(&mut self, key: TabKey) {
        if self.asks_outdated(key) && self.offers_outdated(key) && !self.outdated_waits() {
            // Hidden pages from before the limit go before the engine lets requests through again.
            self.each_window(|s| {
                s.end_live_clips();
                s.browse_skipped();
            });
            self.core.continue_chromium(true);
            check_chromium(&self.core);
        }
    }

    pub fn stop_outdated(&mut self) {
        self.core.continue_chromium(false);
        check_chromium(&self.core);
    }

    /// Whether Settings has to draw its bar or take it away.
    pub fn outdated_moved(&mut self) -> bool {
        let holds = self.core.chromium_continues.get().is_some();
        std::mem::replace(&mut self.outdated.in_settings, holds) != holds
    }

    /// Opens the closed pages once the user goes on, and closes every page once that ends, those of
    /// extensions included, and stops the downloads.
    pub fn poll_outdated(&mut self) -> bool {
        if self.outdated.held && self.outdated.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            self.outdated.looked = Some(Instant::now());
            check_chromium(&self.core);
        }
        let holds = self.core.chromium_continues.get().is_some();
        if std::mem::replace(&mut self.outdated.held, holds) == holds {
            return false;
        }
        self.outdated.asked = None;
        if !holds {
            self.stop_outdated();
            crate::web::settle_downloads(self, |_| true);
            for profile in self.library.transfers.iter().map(|t| t.profile).collect::<std::collections::HashSet<_>>() {
                self.fail_transfers(profile, false);
            }
        }
        self.each_window(|s| {
            // Closes the developer tools, which Chromium shows in a window without the bar.
            s.dev.look_again();
            for key in s.live.keys().copied().collect::<Vec<_>>() {
                if holds && s.says_outdated(key) {
                    s.live_mut(key).failed = None;
                }
            }
            if !holds {
                for key in s.pages.keys().copied().collect::<Vec<_>>() {
                    s.drop_page(key);
                }
            }
            s.sync();
        });
        self.reopen_extensions();
        true
    }
}

impl State {
    /// A tab that says Chromium is too old `days` after its release, for the `--snap` scenes and the
    /// tests; false where its profile does not open, so that its level is unknown.
    pub fn demo_outdated(&mut self, days: i64) -> bool {
        self.outdated.only_engine = true;
        let now = browser_core::now();
        self.core.chromium_released.set(now - days * 86_400_000);
        self.core.updates.set(staleness::Updates { checks_on: true, feed_verified_at: Some(now), critical_waiting_since: None, newest: true });
        check_chromium(&self.core);
        let Some(key) = self.model.active else { return false };
        self.live_mut(key).failed = Some(self.core.chromium_staleness.get().message().into());
        self.sync();
        self.profile_of(key).is_some_and(|(private, profile)| self.engine.open_profile(&self.core, private, profile))
    }

    pub fn demo_outdated_ask(&mut self) {
        self.outdated.asked = self.model.active.map(|key| (key, Instant::now() - browser_core::prompts::BYPASS_DELAY));
    }
}

/// The second question, in the page's place.
pub fn confirm(s: &State, key: TabKey, p: &Palette) -> El {
    col()
        .key("outdated-confirm")
        .role("alertdialog")
        .label(staleness::CONFIRM_TITLE)
        .padding(space::S6)
        .gap(space::S4)
        .radius(radius::card())
        .border(1.0, p.danger)
        .child(text(staleness::CONFIRM_TITLE).font(type_::STRONG).color(p.ink).wrap())
        .child(body(staleness::CONFIRM.into(), p))
        .child(small(staleness::CONFIRM_TERMS, p))
        .child(
            row()
                .gap(space::S4)
                .center_y()
                .child(action("outdated-cancel", "Cancel", Look::Main, false, p, move |s, _| s.ask_outdated(key, false)))
                .child(spacer())
                .child(action("outdated-continue", "Continue for 24 Hours", Look::Danger, s.outdated_waits(), p, move |s, _| s.continue_outdated(key))),
        )
}

/// How much of a window's height the bar takes.
pub fn taken(s: &State) -> f32 {
    if s.core.chromium_continues.get().is_some() { BAR } else { 0.0 }
}

/// `root`, a whole window, above the bar that says the browser is outdated. The bar has its own
/// place at the window's foot, drawn last, so that no page and nothing over one covers it.
pub fn over_bar(s: &State, root: El) -> El {
    if s.core.chromium_continues.get().is_none() {
        return root;
    }
    let p = &s.secure_palette();
    let bar = row()
        .w_full()
        .min_h(BAR - 1.0)
        .flex_wrap()
        .px(space::S5)
        .py(space::S2)
        .gap(space::S4)
        .center_y()
        .child(glyph("triangle-alert", 15.0, p.danger))
        .child(text(staleness::HOLDS).font(type_::BODY).color(p.ink).wrap().grow(1.0).shrink().min_w(160.0))
        .child(action("outdated-stop", "Stop Using It", Look::Plain, false, p, |s, _| s.stop_outdated()));
    col()
        .w_full()
        .h_full()
        .child(root.grow(1.0).shrink().min_h(0.0))
        .child(col().key("outdated-bar").role("status").label(staleness::HOLDS).w_full().fill(p.float).child(el().w_full().h(1.0).fill(p.line)).child(bar))
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    /// `days` after Chromium's release; `None` on the Mac, where a test has no WebKit to open a
    /// profile with, whose level is then unknown.
    fn closed(days: i64) -> Option<State> {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        s.demo_outdated(days).then_some(s)
    }

    fn window(s: State) -> Runtime<State> {
        let mut rt = Runtime::new(s, crate::views::view, (1100.0, 760.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn going_on_takes_two_answers() {
        let Some(mut s) = closed(28) else { return };
        s.tests_settle();
        let key = s.model.active.unwrap();
        assert!(s.offers_outdated(key));
        let mut rt = window(s);
        rt.click("outdated-ask");
        settle(&mut rt);
        assert!(rt.find("outdated-confirm").is_some() && rt.find("retry").is_none());
        rt.click("outdated-continue");
        assert!(rt.state.core.chromium_continues.get().is_none(), "a second click right away answers nothing");
        rt.update(|s, _| s.demo_outdated_ask());
        settle(&mut rt);
        rt.click("outdated-continue");
        assert!(rt.state.core.chromium_continues.get().is_some());
        rt.update(|s, _| assert!(s.poll_outdated() && s.live[&key].failed.is_none()));
    }

    #[test]
    fn nothing_is_offered_where_it_may_not_hold() {
        let Some(s) = closed(42) else { return };
        assert!(!s.offers_outdated(s.model.active.unwrap()), "past the last day");
        let mut s = closed(28).unwrap();
        let key = s.model.active.unwrap();
        s.outdated.only_engine = false;
        assert!(!s.offers_outdated(key), "another engine shows the page");
        s.outdated.only_engine = true;
        s.core.feed_verified(s.core.judged_now(), false);
        assert!(!s.offers_outdated(key), "a newer version is there");
        s.core.feed_verified(s.core.judged_now(), true);
        assert!(s.offers_outdated(key) && !s.continues_in(TabKey { private: true, ..key }, "https://a.test/"));
        s.site_shield(Some(ShieldLevel::Lockdown));
        assert!(!s.offers_outdated(key) && s.continues_in(key, "https://b.test/"), "only the site at Lockdown");
        s.model.agent_profile = s.profile_of(key).map(|(_, id)| id);
        assert!(!s.continues_in(key, "https://b.test/"));
        s.model.agent_profile = None;
        s.set_shield(ShieldLevel::Lockdown);
        s.site_shield(Some(ShieldLevel::Standard));
        assert_eq!(s.url_level(key, &"https://a.test/".parse().unwrap()), ShieldLevel::Standard);
        assert!(!s.continues_in(key, "https://a.test/"), "a profile at Lockdown, whatever its sites have");
    }

    #[test]
    fn a_hidden_page_from_before_goes_when_going_on_starts() {
        let Some(mut s) = closed(28) else { return };
        s.tests_settle();
        let key = s.model.active.unwrap();
        let (_, profile) = s.model.profile().unwrap();
        let png = engine::favicon::png_from_premultiplied(8, 8, vec![255; 256]).unwrap();
        browser_core::easel::add_clip(&s.core.disk, profile, png, "https://a.test/").unwrap();
        let easel = s.core.disk.easels(profile).unwrap()[0].id;
        let clip = s.core.disk.easel_items(profile, easel).unwrap()[0].id;
        browser_core::easel::set_live(&s.core.disk, profile, clip, true).unwrap();
        s.open_easel(easel);
        assert!(s.poll_live_clips().is_some());
        s.demo_outdated_ask();
        s.continue_outdated(key);
        assert!(s.core.chromium_continues.get().is_some() && s.poll_live_clips().is_none());
    }

    #[test]
    fn every_window_says_so_until_one_click_closes_every_page() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        s.demo_outdated(28);
        let key = s.model.active.unwrap();
        s.set_developer(true);
        assert!(s.offers_inspector(key));
        s.core.continue_chromium(true);
        assert!(!s.offers_inspector(key), "its window would have no bar");
        assert!(s.poll_outdated() && !s.poll_outdated());
        s.pages.insert(key, crate::web::tests_page());
        let profile = s.model.profile().unwrap();
        let path = "/tmp/7.zip".into();
        s.download_event(profile, true, engine::Event::DownloadProgress { id: 7, retry: None, path, done: 1, total: None, paused: false });
        s.page_fullscreen = Some(key);
        let mut rt = window(s);
        let [x, y, wide, high] = rt.presented("outdated-bar").unwrap().0;
        assert!(x == 0.0 && wide == 1100.0 && y + high == 760.0, "{:?}", [x, y, wide, high]);
        assert_ne!(crate::views::alone(&rt.state), rt.state.owns_full_screen(key), "beside a page in full screen too");
        rt.update(|s, tx| {
            s.page_fullscreen = None;
            s.bar.menu_at = (400.0, 700.0);
            let entry = crate::menus::Entry::Item(crate::menus::Item::new("a", "A"));
            crate::menus::open(s, tx, "sidebar-pointer", rune::Side::Bottom, rune::Align::Start, 240.0, vec![entry], |_, _, _| {});
        });
        settle(&mut rt);
        let menu = rt.presented("menu-sidebar-pointer").unwrap().0;
        assert!(menu[1] + menu[3] < y && y == 760.0 - taken(&rt.state), "a menu stays above it, {menu:?}");
        rt.update(|s, _| s.menu = None);
        settle(&mut rt);
        rt.update(|s, tx| {
            tx.set_keymap(s.bindings.keymap());
            tx.focus("outdated-stop", true);
        });
        settle(&mut rt);
        rt.key(rune::KeyEvent { key: rune::Key::Command('k'), mods: rune::Mods::CMD });
        settle(&mut rt);
        assert!(rt.state.command.is_some(), "shortcuts run with the keyboard on the bar");
        rt.update(|s, _| s.command = None);
        settle(&mut rt);
        rt.click("outdated-stop");
        assert!(rt.state.core.chromium_continues.get().is_none());
        rt.update(|s, _| assert!(s.poll_outdated() && !s.pages.contains_key(&key)));
        assert!(rt.state.library.transfers.is_empty() && rt.state.saved_downloads()[0].state == "failed", "its downloads end too");
        settle(&mut rt);
        assert!(rt.find("outdated-bar").is_none());

        rt.update(|s, _| s.core.continue_chromium(true));
        let mut settings = Runtime::new(rt.state, crate::settings::view, (900.0, 700.0), Env::new(true, 1.0));
        settle(&mut settings);
        assert!(settings.find("outdated-bar").is_some());
    }
}
