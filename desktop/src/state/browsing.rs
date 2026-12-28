// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How tabs come, rest and go: the choices of Settings › Tabs and what they do. Every one is kept
//! by the core under its own key, as on Tarn's other clients.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use browser_core::settings::{self, LIVE_TABS, Pressure, SLEEP_AFTER};
use browser_core::{closed, prefs};
use engine::lifecycle::{BACKGROUND_BUDGET, BackForwardTrim, Background, budget_idle, due_to_sleep, heaviest};

use super::*;

/// When each open page was last on screen, for the ones that sleep after a while.
#[derive(Default)]
pub struct Rest {
    shown: HashMap<TabKey, Instant>,
    checked: Option<Instant>,
    trim: BackForwardTrim<TabKey>,
    /// Pages asked what sleeping would lose.
    asked: HashMap<TabKey, Asked>,
    /// Pages kept awake for what the user typed in them, until they are shown again.
    pub typed: HashSet<TabKey>,
    /// Pages that changed their address without loading, and when to keep their history again.
    moved: HashMap<TabKey, Instant>,
    /// The background pages that used the most memory at the last look.
    pub heavy: Vec<TabKey>,
    /// Tabs the user opened that load although another one is shown.
    pub behind: Vec<TabKey>,
    /// Tarn was the app in front at the last look.
    #[cfg(any(target_os = "macos", windows))]
    active: bool,
}

struct Asked {
    /// When a page that does not answer sleeps or, if `spare`, stays awake as one that may hold typed text.
    until: Instant,
    spare: bool,
    /// Its answer, while it may still say that it plays or records.
    keep: Option<engine::page_scripts::PageKeep>,
}

impl Rest {
    /// Lets go of the question put to a page that is gone or used again, and of its answer.
    pub fn forget(&mut self, key: TabKey) {
        self.heavy.retain(|k| *k != key);
        self.behind.retain(|k| *k != key);
        self.asked.remove(&key);
        self.typed.remove(&key);
        self.moved.remove(&key);
    }

    /// Notes that the page moved within itself; a busy one is kept once per `MOVED_WAIT`.
    pub fn moved(&mut self, key: TabKey) {
        self.moved.entry(key).or_insert_with(|| Instant::now() + MOVED_WAIT);
    }
}

const MOVED_WAIT: Duration = Duration::from_secs(2);

/// How many background tabs are marked for the memory they use.
const HEAVY_TABS: usize = 3;
const CHECK_EVERY: Duration = Duration::from_secs(5);
/// How often background pages are looked at while nothing else happens.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// How short the device is of memory, and whether it saves power.
#[cfg(any(target_os = "macos", windows))]
fn strain() -> (Pressure, bool) {
    use platform::memory::{Level, pressure, saving_power};
    let pressure = match pressure() {
        Level::Normal => Pressure::Normal,
        Level::Warning => Pressure::Warning,
        Level::Critical => Pressure::Critical,
    };
    (pressure, saving_power())
}

#[cfg(target_os = "linux")]
fn strain() -> (Pressure, bool) {
    let pressure = std::fs::read_to_string("/proc/meminfo").map_or(Pressure::Normal, |m| settings::linux_pressure(&m));
    (pressure, crate::native::saving_power())
}

/// How long a page has to say what sleeping would lose.
const KEEP_WAIT: Duration = Duration::from_secs(5);
/// The same when the user put the page to sleep: one that hangs is the one most worth sleeping.
const SLEEP_WAIT: Duration = Duration::from_secs(2);

impl State {
    pub fn live_tabs_choice(&self) -> usize {
        settings::choice(&self.core.disk, settings::LIVE_TABS_KEY, &LIVE_TABS, settings::LIVE_TABS_DEFAULT)
    }

    pub fn set_live_tabs(&mut self, choice: usize) {
        self.core.disk.set_setting(settings::LIVE_TABS_KEY, LIVE_TABS[choice]).ok();
        self.fit_live_tabs();
    }

    /// Puts pages past the limit to sleep; none while tabs never sleep.
    pub fn fit_live_tabs(&mut self) {
        let shown = self.on_screen();
        let now = Instant::now();
        let used: HashSet<TabKey> = self.pages.keys().copied().filter(|k| self.page_in_use(*k, now)).collect();
        let awake = |k: TabKey| shown.contains(&k) || used.contains(&k);
        let evicted = self.model.lifecycle.set_max_live_sparing(settings::live_tabs(&self.core.disk), awake, |k| self.rest.typed.contains(&k));
        if self.prefs.sleep_tabs {
            self.let_sleep(evicted);
            self.sync();
        }
    }

    pub fn sleep_after_choice(&self) -> usize {
        settings::choice(&self.core.disk, settings::SLEEP_AFTER_KEY, &SLEEP_AFTER.map(|(name, _)| name), settings::SLEEP_AFTER_DEFAULT)
    }

    pub fn set_sleep_after(&mut self, choice: usize) {
        self.core.disk.set_setting(settings::SLEEP_AFTER_KEY, SLEEP_AFTER[choice].0).ok();
    }

    pub fn set_archive_after(&mut self, choice: usize) {
        self.core.disk.set_setting(closed::ARCHIVE_AFTER_SETTING, closed::ARCHIVE_AFTER[choice].0).ok();
        self.archive_unused();
    }

    /// Whether New Tab shows the start page, else the command bar.
    pub fn new_tab_shows_start(&self) -> bool {
        prefs::NEW_TAB_START_PAGE.on(&self.core.disk)
    }

    /// A tap on a haptic trackpad, unless the user turned them off.
    pub fn haptic(&self, event: browser_core::haptics::Event) {
        if prefs::HAPTICS.on(&self.core.disk) {
            crate::native::tap(event.kind());
        }
    }

    pub fn copy_url(&self, link: String, tx: &mut rune::Tx) {
        tx.copy(link);
        self.haptic(browser_core::haptics::Event::Copied);
    }

    pub fn set_switch(&mut self, switch: prefs::Switch, on: bool) {
        if !self.core.set_switch(switch, on) {
            return self.warn(prefs::not_saved(switch.key));
        }
        match switch {
            prefs::HISTORY_TEXT if !on => self.forget_page_text(),
            browser_core::passwords::AUTOFILL => self.each_window(|s| s.give_all_logins()),
            prefs::FAVORITES_EVERYWHERE => self.each_window(State::reread_space),
            prefs::AUTO_HIDE_SIDEBAR => self.each_window(|s| s.sidebar = !on),
            _ => {}
        }
        if switch == prefs::SORT_DOWNLOADS {
            crate::web::sort_downloads(&self.core);
        }
        if switch == browser_core::system_screenshots::SHOW {
            self.read_shots();
        }
        #[cfg(target_os = "macos")]
        if switch == prefs::ORIGINAL_LOGO {
            crate::native::show_logo(on);
        }
    }

    pub fn set_toolbar(&mut self, design: prefs::ToolbarDesign) {
        for (switch, on) in design.switches() {
            self.set_switch(switch, on);
        }
    }

    /// Turns a core switch over from the command bar and says how it stands.
    pub fn flip(&mut self, switch: prefs::Switch, what: &str) {
        let on = !switch.on(&self.core.disk);
        self.set_switch(switch, on);
        if switch.on(&self.core.disk) != on {
            return;
        }
        self.show_toast(format!("{what} {}", if on { "on" } else { "off" }));
    }

    /// Keeps the page's history and place for when the tab opens again.
    pub fn keep_page_state(&self, key: TabKey) {
        let (Some(page), Ok(tab)) = (self.pages.get(&key), self.core.store(key.private).tab(key.id)) else { return };
        // One still on its way to the tab's address would bring back the page before it.
        let Some(url) = page.committed_url().filter(|url| url.as_str() == tab.url) else { return };
        let level = self.model.level_for(&self.core, key, url.as_str());
        browser_core::tabs::keep_page_state(&self.core, key, level, || page.interaction_state().filter(|_| !page.cleared.get() && !self.left_store(key, page)));
    }

    pub fn keep_page_states(&self) {
        self.pages.keys().for_each(|key| self.keep_page_state(*key));
    }

    pub fn sleep_page(&mut self, key: TabKey) {
        self.keep_page_state(key);
        self.drop_page(key);
        self.model.lifecycle.remove(key);
    }

    /// Puts each page to sleep once it says that it holds no typed text. One that holds some, or
    /// does not say in time, stays awake, at most `MAX_SPARED` of them; so does one in use.
    pub fn let_sleep(&mut self, keys: impl IntoIterator<Item = TabKey>) {
        for key in keys {
            if self.page_in_use(key, Instant::now()) {
                self.model.lifecycle.keep(key);
                continue;
            }
            self.ask_media_use(key);
            let spare = !self.rest.typed.remove(&key);
            self.ask_to_sleep(key, spare);
        }
    }

    /// Puts a page to sleep once it says where it is scrolled to; with `spare`, unless it holds
    /// typed text. Until then it stays live, as the least recently used.
    pub fn ask_to_sleep(&mut self, key: TabKey, spare: bool) {
        let until = Instant::now() + if spare { KEEP_WAIT } else { SLEEP_WAIT };
        if let Some(asked) = self.rest.asked.get_mut(&key) {
            if asked.spare && !spare {
                *asked = Asked { until, spare, keep: None };
            }
        } else if self.pages.get(&key).is_some_and(|page| page.ask_keep(&self.engine, key)) {
            self.rest.asked.insert(key, Asked { until, spare, keep: None });
        } else {
            return self.sleep_page(key);
        }
        self.model.lifecycle.keep(key);
    }

    pub fn keep_answered(&mut self, key: TabKey, keep: Option<engine::page_scripts::PageKeep>) {
        let Some(mut asked) = self.rest.asked.remove(&key).filter(|_| !self.on_screen().contains(&key)) else { return };
        let now = Instant::now();
        let keep = keep.or(asked.keep.take());
        if asked.spare && self.live.get(&key).is_some_and(|l| l.media.open(now)) {
            if asked.until > now {
                self.rest.asked.insert(key, Asked { keep, ..asked });
            }
            return;
        }
        if asked.spare && self.page_in_use(key, now) {
            return;
        }
        if asked.spare && keep.is_none_or(|keep| keep.edited) && self.rest.typed.len() < engine::lifecycle::MAX_SPARED {
            self.rest.typed.insert(key);
            return;
        }
        let place = keep.map(|keep| keep.scroll).filter(|at| *at != (0., 0.));
        let url = self.pages.get(&key).and_then(crate::web::Page::url);
        self.live_mut(key).scroll_back = url.zip(place);
        self.sleep_page(key);
        self.sync();
    }

    pub fn media_answered(&mut self, key: TabKey, used: bool) {
        if !self.pages.contains_key(&key) {
            return;
        }
        self.live_mut(key).media.answered(used);
        if let Some(keep) = self.rest.asked.get_mut(&key).and_then(|asked| asked.keep.take()) {
            self.keep_answered(key, Some(keep));
        }
    }

    /// Scrolls a page that slept back to where it was, once the same page is there again.
    pub fn scroll_back(&mut self, key: TabKey) {
        if let Some((slept, at)) = self.live_mut(key).scroll_back.take()
            && let Some(page) = self.pages.get(&key).filter(|p| p.url().is_some_and(|url| url == slept))
        {
            page.scroll_to(at);
        }
    }

    /// Lets pages rest that were off screen for as long as the setting says; one in use
    /// stays awake. Returns when to look again while any page is in the background.
    pub fn rest_pages(&mut self) -> Option<Duration> {
        let now = Instant::now();
        let silent: Vec<TabKey> = self.rest.asked.iter().filter(|(_, asked)| asked.until <= now).map(|(key, _)| *key).collect();
        for key in silent {
            self.keep_answered(key, None);
        }
        let stuck: Vec<TabKey> = self.live.iter().filter(|(_, l)| l.switching.is_some_and(|at| at <= now)).map(|(key, _)| *key).collect();
        stuck.into_iter().for_each(|key| self.finish_switch(key, None));
        let moved: Vec<TabKey> = self.rest.moved.extract_if(|_, at| *at <= now).map(|(key, _)| key).collect();
        moved.into_iter().for_each(|key| self.keep_page_state(key));
        self.rest_idle(now);
        let shown = self.on_screen();
        let background = self.pages.keys().any(|k| !shown.contains(k)).then_some(LOOK_AGAIN);
        let due =
            self.rest.asked.values().map(|asked| asked.until).chain(self.rest.moved.values().copied()).chain(self.live.values().filter_map(|l| l.switching));
        due.map(|at| at.saturating_duration_since(now)).chain(background).min()
    }

    /// Puts background pages to sleep: those off screen for as long as the setting says, sooner
    /// while memory or power is short, and the heaviest beyond this window's part of the budget.
    fn rest_idle(&mut self, now: Instant) {
        if self.rest.checked.is_some_and(|at| now.duration_since(at) < CHECK_EVERY) {
            return;
        }
        self.rest.checked = Some(now);
        let (pressure, saving_power) = strain();
        let after = settings::sleep_after(&self.core.disk).filter(|_| self.prefs.sleep_tabs);
        let max_idle = settings::max_idle(after, pressure, saving_power);
        self.measure_pages();
        let pages: Vec<TabKey> = self.pages.keys().copied().collect();
        for key in pages {
            self.ask_media_use(key);
        }
        let windows = 1 + self.parked.values().filter(|w| w.open).count() as u64;
        let heavy = self.rest.heavy.clone();
        let due = self.due_to_rest(now, max_idle, BACKGROUND_BUDGET / windows);
        if !due.is_empty() || heavy != self.rest.heavy {
            self.let_sleep(due);
            self.sync();
        }
        #[cfg(any(target_os = "macos", windows))]
        {
            let active = crate::native::app_active();
            if engine::lifecycle::release_memory(false, std::mem::replace(&mut self.rest.active, active), active) {
                platform::memory::release_free();
            }
        }
    }

    /// The background pages to put to sleep now; without `max_idle`, tabs never sleep.
    fn due_to_rest(&mut self, now: Instant, max_idle: Option<Duration>, budget: u64) -> Vec<TabKey> {
        let shown = self.on_screen();
        let pages: Vec<TabKey> = self.pages.keys().copied().collect();
        self.rest.shown.retain(|k, _| pages.contains(k));
        for key in self.rest.trim.due(pages.iter().map(|k| (*k, shown.contains(k))), now) {
            if let Some(view) = self.pages[&key].webkit() {
                view.drop_back_forward_cache();
            }
        }
        let mut background = Vec::new();
        for tab in pages {
            let used = self.page_in_use(tab, now);
            let seen = self.rest.shown.entry(tab).or_insert(now);
            if shown.contains(&tab) || used {
                *seen = now;
            }
            let idle = now.duration_since(*seen);
            if shown.contains(&tab) {
                continue;
            }
            background.push(Background {
                tab,
                memory: self.page_share(tab),
                idle,
                used: used || self.rest.typed.contains(&tab) || self.rest.asked.contains_key(&tab),
                loading: self.live.get(&tab).is_some_and(|l| l.loading),
                pinned: self.pinned(tab),
            });
        }
        let ranked = background.iter().map(|b| (b.tab, b.memory, self.live.get(&b.tab).is_some_and(|l| l.playing), budget_idle(b.idle, b.pinned)));
        self.rest.heavy = heaviest(ranked, HEAVY_TABS);
        due_to_sleep(background, max_idle, budget)
    }

    /// Whether sleeping would cut off what the page does: media, a call, a recording, an agent's
    /// work or a sign-in left for another tab.
    fn page_in_use(&self, key: TabKey, now: Instant) -> bool {
        self.live.get(&key).is_some_and(|l| l.playing || l.media.holds(now)) || self.agent_gate(key).is_some() || self.peeks(key)
    }

    fn ask_media_use(&mut self, key: TabKey) {
        if self.pages.get(&key).is_some_and(|p| p.webkit().is_some() || p.osr().is_some())
            && self.live_mut(key).media.ask(Instant::now())
            && let Some(page) = self.pages.get(&key)
        {
            page.ask_media_use(&self.engine, key);
        }
    }

    fn pinned(&self, key: TabKey) -> bool {
        let kind = self.model.tab(key).map(|t| t.kind).or_else(|| self.core.store(key.private).tab(key.id).ok().map(|t| t.kind));
        kind.is_some_and(|kind| kind != TabKind::Ephemeral)
    }
}

#[cfg(test)]
mod tests {
    use browser_core::memory::Cost;
    use engine::page_scripts::PageKeep;

    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_closed_tab_comes_back_with_its_page_and_a_new_address_drops_it() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let kept = |s: &State, key: TabKey| s.core.disk.interaction_state(key.id).unwrap();
        s.core.disk.set_interaction_state(key.id, Some(&[7])).unwrap();
        s.close_tab(key);
        s.reopen_tab();
        let back = s.model.active.unwrap();
        assert_eq!(kept(&s, back).as_deref(), Some(&[7][..]));
        s.sleep_page(back);
        assert!(kept(&s, back).is_some(), "a page that has not come up yet changes nothing");
        s.load_in(back, "https://b.test/");
        assert_eq!(kept(&s, back), None);
    }

    /// A state with a page off screen that was just asked what sleeping would lose.
    fn asked() -> (State, TabKey) {
        let mut s = fresh();
        s.new_tab("https://form.test/");
        let key = s.model.active.unwrap();
        s.new_tab("https://shown.test/");
        s.pages.insert(key, crate::web::tests_page());
        s.rest.asked.insert(key, Asked { until: Instant::now() + KEEP_WAIT, spare: true, keep: None });
        (s, key)
    }

    #[test]
    fn a_background_page_sleeps_only_once_it_says_it_holds_no_typed_text() {
        let typed = PageKeep { edited: true, ..Default::default() };
        for (answer, awake) in [(Some(PageKeep::default()), false), (Some(typed), true), (None, true)] {
            let (mut s, key) = asked();
            s.let_sleep([key]);
            assert!(s.pages.contains_key(&key), "not before it answered");
            s.keep_answered(key, answer);
            assert_eq!(s.pages.contains_key(&key), awake, "{answer:?}");
            assert_eq!(s.model.lifecycle.live().any(|k| k == key), awake, "{answer:?}");
        }
    }

    #[test]
    fn a_tab_changes_its_engine_once_its_page_answers_or_the_wait_is_over() {
        let switching = |wait| {
            let mut s = fresh();
            s.new_tab("https://shop.test/");
            let key = s.model.active.unwrap();
            s.pages.insert(key, crate::web::tests_page());
            s.live_mut(key).switching = Some(Instant::now() + wait);
            (s, key)
        };
        let (mut s, key) = switching(SLEEP_WAIT);
        assert!(s.rest_pages().is_some_and(|wait| wait <= SLEEP_WAIT), "looked at again even while nothing else happens");
        assert!(s.pages.contains_key(&key), "the page may still answer");
        s.finish_switch(key, None);
        assert!(!s.pages.contains_key(&key));
        s.pages.insert(key, crate::web::tests_page());
        s.finish_switch(key, None);
        assert!(s.pages.contains_key(&key), "a second answer closes no page of the new engine");
        let (mut s, key) = switching(Duration::ZERO);
        s.rest_pages();
        assert!(!s.pages.contains_key(&key), "a page that never answers does not hold the switch up");
        let (mut s, key) = switching(SLEEP_WAIT);
        let profile = s.profile_of(key).unwrap();
        s.drop_handovers(profile);
        assert!(s.live[&key].switching.is_none(), "what was read before the site's data was deleted is not carried over");
    }

    #[test]
    fn a_page_that_does_not_answer_in_time_or_is_shown_again_stays_awake() {
        let (mut s, key) = asked();
        s.rest.asked.get_mut(&key).unwrap().until = Instant::now();
        s.rest_pages();
        s.keep_answered(key, Some(PageKeep::default()));
        assert!(s.pages.contains_key(&key), "an answer after the wait counts no more");
        let (mut s, key) = asked();
        s.select_key(key);
        assert!(s.rest.asked.is_empty(), "text typed since is not lost to the earlier answer");
    }

    #[test]
    fn a_page_that_is_not_there_yet_sleeps_at_once() {
        let (mut s, key) = asked();
        s.rest.forget(key);
        s.let_sleep([key]);
        assert!(!s.pages.contains_key(&key));
    }

    #[test]
    fn a_tab_the_user_puts_to_sleep_waits_only_for_its_place() {
        for answer in [Some(PageKeep { edited: true, scroll: (0., 9.) }), None] {
            let (mut s, key) = asked();
            s.sleep(vec![key]);
            assert!(s.pages.contains_key(&key));
            assert!(s.rest_pages().is_some_and(|wait| wait <= SLEEP_WAIT), "looked at again even while nothing else happens");
            s.keep_answered(key, answer);
            assert!(!s.pages.contains_key(&key), "{answer:?}");
        }
    }

    #[test]
    fn no_more_than_the_cap_stay_awake_for_typed_text_or_silence() {
        let mut s = fresh();
        s.set_live_tabs(0);
        let limit = settings::live_tabs(&s.core.disk);
        let keys: Vec<TabKey> = (0..limit + engine::lifecycle::MAX_SPARED + 3)
            .map(|n| {
                s.new_tab(&format!("https://site{n}.test/"));
                s.model.active.unwrap()
            })
            .collect();
        let shown = *keys.last().unwrap();
        for (n, key) in keys.iter().filter(|k| **k != shown).enumerate() {
            s.pages.insert(*key, crate::web::tests_page());
            s.rest.asked.insert(*key, Asked { until: Instant::now() + KEEP_WAIT, spare: true, keep: None });
            s.keep_answered(*key, (n % 2 == 0).then_some(PageKeep { edited: true, ..Default::default() }));
        }
        let awake = |s: &State| keys.iter().filter(|k| **k != shown && s.pages.contains_key(k)).count();
        assert_eq!(awake(&s), engine::lifecycle::MAX_SPARED);
        s.rest.shown.extend(keys.iter().map(|k| (*k, Instant::now().checked_sub(Duration::from_secs(60)).unwrap())));
        s.rest.checked = None;
        s.rest_pages();
        assert_eq!(awake(&s), engine::lifecycle::MAX_SPARED, "not asked again before they are shown");
        let kept = *s.rest.typed.iter().next().unwrap();
        s.select_key(kept);
        assert!(!s.rest.typed.contains(&kept), "shown again, the page answers afresh");
    }

    fn minutes(n: u64) -> Duration {
        Duration::from_secs(n * 60)
    }

    /// Background tabs with a page each, unused for `idle` minutes and holding `mb`; one more tab is shown.
    fn background(s: &mut State, tabs: &[(u64, u64)]) -> (Vec<TabKey>, Instant) {
        let now = Instant::now() + minutes(600);
        let mut open = |idle: &u64, mb: &u64| {
            s.new_tab(&format!("https://{idle}-{mb}.test/"));
            let key = s.model.active.unwrap();
            s.pages.insert(key, crate::web::tests_page());
            s.rest.shown.insert(key, now - minutes(*idle));
            s.library.memory.set_cost(key, Cost { footprint: mb << 20, cpu: None, sharing: 1 });
            key
        };
        let keys = tabs.iter().map(|(idle, mb)| open(idle, mb)).collect();
        s.new_tab("https://shown.test/");
        (keys, now)
    }

    #[test]
    fn the_heaviest_background_tabs_sleep_beyond_the_memory_budget() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(20, 700), (20, 600), (5, 500), (20, 100)]);
        assert!(s.due_to_rest(now, Some(minutes(60)), 4 << 30).is_empty());
        assert_eq!(s.due_to_rest(now, Some(minutes(60)), 1 << 30), [keys[0], keys[1]], "not the one just used");
        assert!(s.due_to_rest(now, None, 0).is_empty(), "tabs never sleep");
        assert_eq!(s.due_to_rest(now, Some(Duration::ZERO), 4 << 30).len(), 4, "short of memory, every idle one");
    }

    #[test]
    fn the_background_tabs_that_use_the_most_memory_are_marked_until_shown() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(20, 100), (20, 600), (0, 900), (20, 500), (20, 400)]);
        s.due_to_rest(now, None, 4 << 30);
        s.sync();
        let marked = |s: &State| keys.iter().map(|k| s.tab(*k).unwrap().heavy).collect::<Vec<_>>();
        assert_eq!(marked(&s), [false, true, false, true, true], "not the one just used");
        s.select_key(keys[1]);
        s.select_key(keys[0]);
        assert_eq!(marked(&s), [false, false, false, true, true], "not once it was looked at");
    }

    #[test]
    fn a_pinned_tab_sleeps_only_for_the_budget() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(90, 700)]);
        s.toggle_pin(keys[0]);
        assert!(s.due_to_rest(now, Some(minutes(60)), 1 << 30).is_empty());
        assert_eq!(s.due_to_rest(now, Some(minutes(60)), 1 << 20), keys);
    }

    #[test]
    fn a_background_tab_playing_sound_stays_awake_for_the_budget_the_limit_and_its_own_answer() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(90, 900), (90, 900)]);
        s.live_mut(keys[0]).playing = true;
        assert_eq!(s.due_to_rest(now, Some(Duration::ZERO), 0), [keys[1]], "short of memory and over the budget");
        s.let_sleep(keys.clone());
        assert_eq!(keys.iter().map(|k| s.pages.contains_key(k)).collect::<Vec<_>>(), [true, false], "over the limit of awake tabs");
        assert!(s.model.lifecycle.live().any(|k| k == keys[0]));
        s.rest.asked.insert(keys[0], Asked { until: Instant::now() + KEEP_WAIT, spare: true, keep: None });
        s.keep_answered(keys[0], Some(PageKeep::default()));
        assert!(s.pages.contains_key(&keys[0]), "sound that began while it was asked");
        s.live_mut(keys[0]).playing = false;
        s.let_sleep([keys[0]]);
        assert!(!s.pages.contains_key(&keys[0]), "silent again");
    }

    #[test]
    fn a_silent_call_or_muted_video_stays_awake_and_a_load_without_end_does_not() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(90, 900), (90, 900)]);
        s.live_mut(keys[0]).media.answered(true);
        s.live_mut(keys[1]).loading = true;
        assert_eq!(s.due_to_rest(now, Some(Duration::ZERO), 0), [keys[1]]);
        s.let_sleep([keys[0]]);
        assert!(s.pages.contains_key(&keys[0]) && s.model.lifecycle.live().any(|k| k == keys[0]));
        s.live_mut(keys[0]).media.answered(false);
        s.let_sleep([keys[0]]);
        assert!(!s.pages.contains_key(&keys[0]));
    }

    #[test]
    fn a_page_does_not_sleep_while_it_may_still_say_that_it_plays() {
        let mut s = fresh();
        let (keys, _) = background(&mut s, &[(90, 900)]);
        s.live_mut(keys[0]).media.answered(false);
        s.live_mut(keys[0]).media.ask(Instant::now());
        s.rest.asked.insert(keys[0], Asked { until: Instant::now() + KEEP_WAIT, spare: true, keep: None });
        s.keep_answered(keys[0], Some(PageKeep::default()));
        assert!(s.pages.contains_key(&keys[0]), "its last no may no longer hold");
        s.media_answered(keys[0], false);
        assert!(!s.pages.contains_key(&keys[0]), "it said no again");
    }

    #[test]
    fn a_tab_with_typed_text_or_a_question_open_is_not_asked_again_for_the_budget() {
        let mut s = fresh();
        let (keys, now) = background(&mut s, &[(90, 900), (90, 900)]);
        s.rest.typed.insert(keys[0]);
        s.rest.asked.insert(keys[1], Asked { until: Instant::now() + KEEP_WAIT, spare: true, keep: None });
        assert!(s.due_to_rest(now, Some(Duration::ZERO), 0).is_empty());
    }
}
