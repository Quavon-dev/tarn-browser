// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::site::{set_categories, warning_heading, warning_reason};
use browser_core::tabs::TabKey;
use shield::Category;
use shield::update::{SETTING, configured};
use url::Url;

use crate::data::Platform;
use crate::shell::Shell;

#[cfg(target_os = "android")]
const LOCKDOWN_DATA: &str = "keeps website data in a throwaway store that Tarn deletes at the next launch";
#[cfg(not(target_os = "android"))]
const LOCKDOWN_DATA: &str = "keeps website data in memory";

pub const UPDATES_NOTE: &str = "Downloads the signed filter lists from GitHub, which learns your IP address. Every list is downloaded whatever you switch on, so the download does not reveal your choices.";

impl<D: Platform> Shell<D> {
    pub fn filter_updates(&self) -> bool {
        self.core.disk.setting(SETTING).ok().flatten().as_deref() != Some("off")
    }

    pub fn set_filter_updates(&mut self, on: bool) {
        self.set_choice(browser_core::onboarding::privacy::FILTER_UPDATES, on);
    }

    pub fn filter_status(&self) -> String {
        if self.filters.updates {
            format!("GitHub, once a day. {}", self.filters.summary())
        } else {
            format!("Off; Tarn downloads no filter lists and keeps the installed ones. {}", self.filters.summary())
        }
    }

    pub fn filters_loaded(&mut self, error: Option<String>) {
        self.filters_held = false;
        if error.is_some() {
            self.filters.error = error;
        }
    }

    pub fn set_categories(&self) -> Vec<Category> {
        set_categories(|key| self.core.disk.setting(key).ok().flatten())
    }

    pub fn lists_note(&self) -> &'static str {
        match (configured(), self.filters.installed.is_some(), self.filters.updates) {
            (false, ..) => "This build has no filter lists; only Shield's built-in rules apply.",
            (true, true, _) => "These switches apply the filter lists installed on this device. Cookie banners uses EasyList Cookie and uBlock Cookie Notices.",
            (true, false, true) => {
                "No filter lists are installed on this device yet; they download with the next filter-list update, and these switches apply once they are. Cookie banners then uses EasyList Cookie and uBlock Cookie Notices."
            }
            (true, false, false) => {
                "No filter lists are installed on this device; turn on Download filter-list updates to get them. Cookie banners then uses EasyList Cookie and uBlock Cookie Notices."
            }
        }
    }

    pub fn levels_note(&self) -> String {
        let standard = if self.filters.installed.is_some() {
            "Standard blocks ads and trackers with the filter lists you switched on, removes tracking parameters from addresses you open and blocks requests to your private network."
        } else {
            "Standard removes tracking parameters from addresses you open and blocks requests to your private network."
        };
        format!("{standard} Strict adds HTTPS-only. Lockdown also turns JavaScript off and {LOCKDOWN_DATA}.")
    }

    /// Flips a domain-set switch; the sets of what is now off go at once, without reading the cache.
    pub fn toggle_set_switch(&mut self, key: &str) -> Option<SetsChange> {
        let on = !self.filter_switch(key);
        self.set_filter_switch(key, on).then(|| self.sets_change())
    }

    pub fn sets_change(&self) -> SetsChange {
        self.set_switches.set(self.set_switches.get() + 1);
        SetsChange { keep: self.set_categories(), read: browser_core::onboarding::privacy::BLOCK_DANGEROUS.on(&self.core.disk) }
    }

    /// The categories whose sets, read from cached bundle `version`, may go in: none once a newer
    /// bundle is installed.
    pub fn cached_sets_keep(&self, version: u64) -> Option<Vec<Category>> {
        self.filters.version.is_none_or(|installed| version >= installed).then(|| self.set_categories())
    }

    /// The categories to decode a bundle for again: all that are on, once a domain-set switch
    /// changed since `switches` or one that is on is missing from `decoded`.
    pub fn sets_to_decode(&self, decoded: &[Category], switches: u64) -> Option<Vec<Category>> {
        let on = self.set_categories();
        (switches != self.set_switches.get() || on.iter().any(|c| !decoded.contains(c))).then_some(on)
    }

    /// A switched-on set could not be read back from the installed lists; nothing installed is
    /// missing it for good, since the next update installs it again.
    pub fn sets_unread(&mut self, error: &str) {
        self.notice = Some(format!("Tarn could not read the installed filter lists again ({error}); the next update restores them."));
    }

    pub fn set_switches(&self) -> u64 {
        self.set_switches.get()
    }

    /// A load a switched-on domain set stopped. `popup` is a window the page asked for, refused in
    /// its opener; it and every load in a tab a page opened get no Open Anyway.
    pub(crate) fn listed(&mut self, key: TabKey, url: &str, category: &str, popup: bool) {
        let (Some(category), Ok(parsed)) = (Category::parse(category), Url::parse(url)) else { return };
        if !popup && let Some(page) = self.pages.get_mut(&key) {
            page.loading = false;
        }
        let by_page = self.by_page.contains(&key);
        if category.warns() {
            let message = engine::nav_policy::blocked_message(category, &parsed);
            self.notice = Some(format!("{}. {message} {}", warning_heading(category), warning_reason(category, "device")));
        } else if popup || by_page {
            self.notice = Some(engine::nav_policy::popup_blocked_notice(Some(&parsed)));
        } else {
            let message = engine::nav_policy::blocked_message(category, &parsed);
            self.open_offer = Some((key, parsed.to_string(), message.clone()));
            self.notice = Some(message);
        }
    }
}

pub struct SetsChange {
    pub keep: Vec<Category>,
    pub read: bool,
}
