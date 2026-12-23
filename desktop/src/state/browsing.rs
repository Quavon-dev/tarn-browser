//! How tabs come, rest and go: the choices of Settings › Tabs and what they do. Every one is kept
//! by the core under its own key, as on Tarn's other clients.

use std::time::{Duration, Instant};

use browser_core::settings::{self, LIVE_TABS, SLEEP_AFTER};
use browser_core::{closed, prefs};

use super::*;

/// When each open page was last on screen, for the ones that sleep after a while.
#[derive(Default)]
pub struct Rest {
    shown: HashMap<TabKey, Instant>,
    checked: Option<Instant>,
}

const CHECK_EVERY: Duration = Duration::from_secs(5);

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
        let awake = |k: TabKey| shown.contains(&k) || self.live.get(&k).is_some_and(|l| l.playing);
        let evicted = self.model.lifecycle.set_max_live(settings::live_tabs(&self.core.disk), awake);
        if self.prefs.sleep_tabs {
            evicted.into_iter().for_each(|k| self.drop_page(k));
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

    /// Whether New Tab shows the start page. This shell opens the command bar until the user
    /// chooses, so the core's own default does not count here.
    pub fn new_tab_shows_start(&self) -> bool {
        self.chosen(prefs::NEW_TAB_START_PAGE, false)
    }

    /// A core switch as the user set it, else `unset`.
    pub fn chosen(&self, switch: prefs::Switch, unset: bool) -> bool {
        self.core.disk.setting(switch.key).ok().flatten().map_or(unset, |_| switch.on(&self.core.disk))
    }

    pub fn set_switch(&mut self, switch: prefs::Switch, on: bool) {
        self.core.set_switch(switch, on);
    }

    /// Turns a core switch over from the command bar and says how it stands.
    pub fn flip(&mut self, switch: prefs::Switch, what: &str) {
        let on = !switch.on(&self.core.disk);
        self.set_switch(switch, on);
        self.show_toast(format!("{what} {}", if on { "on" } else { "off" }));
    }

    /// Lets pages rest that were off screen for as long as the setting says; one playing sound
    /// stays awake.
    pub fn rest_pages(&mut self) {
        let now = Instant::now();
        if self.rest.checked.is_some_and(|at| now.duration_since(at) < CHECK_EVERY) {
            return;
        }
        self.rest.checked = Some(now);
        let shown = self.on_screen();
        let pages = &self.pages;
        self.rest.shown.retain(|k, _| pages.contains_key(k));
        let after = settings::sleep_after(&self.core.disk).filter(|_| self.prefs.sleep_tabs);
        let mut idle = Vec::new();
        for key in self.pages.keys() {
            let busy = shown.contains(key) || self.live.get(key).is_some_and(|l| l.playing || l.loading);
            let seen = self.rest.shown.entry(*key).or_insert(now);
            if busy {
                *seen = now;
            } else if after.is_some_and(|after| now.duration_since(*seen) >= after) {
                idle.push(*key);
            }
        }
        if !idle.is_empty() {
            for key in idle {
                self.drop_page(key);
                self.model.lifecycle.remove(key);
            }
            self.sync();
        }
    }
}
