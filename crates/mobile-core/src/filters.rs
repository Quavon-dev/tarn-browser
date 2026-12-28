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
        !D::private_process() && self.core.disk.setting(SETTING).ok().flatten().as_deref() != Some("off")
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
        if category.warns() && !popup && self.model.tab(key).is_some() {
            if let Some(page) = self.pages.get_mut(&key) {
                page.url = parsed.to_string();
                page.blocked = Some((page.url.clone(), category));
            }
            if self.model.active == Some(key) {
                browser_core::prompts::restart(&mut self.warning_shown, std::time::Instant::now());
            }
        } else {
            self.listed_notice(key, &parsed, category, popup);
        }
    }

    /// The same for a refusal that ends no load of `key`: another load goes on there, which keeps the
    /// address, and nothing offers to open what a page asked for.
    pub(crate) fn listed_beside(&mut self, key: TabKey, url: &str, category: &str) {
        let (Some(category), Ok(parsed)) = (Category::parse(category), Url::parse(url)) else { return };
        self.listed_notice(key, &parsed, category, false);
        self.open_offer = None;
    }

    fn listed_notice(&mut self, key: TabKey, parsed: &Url, category: Category, popup: bool) {
        if category.warns() {
            let message = engine::nav_policy::blocked_message(category, parsed);
            self.notice = Some(format!("{}. {message} {}", warning_heading(category), warning_reason(category, "device")));
        } else if popup || self.by_page.contains(&key) {
            self.notice = Some(engine::nav_policy::popup_blocked_notice(Some(parsed)));
        } else {
            let message = engine::nav_policy::blocked_message(category, parsed);
            self.open_offer = Some((key, parsed.to_string(), message.clone()));
            self.notice = Some(message);
        }
    }
}

impl<D: Platform> Shell<D> {
    /// "Visit Anyway" on a malware warning: lets this exact host through in the tab's profile until
    /// quit, then loads it. Presses in the first moments after the
    /// page showed are ignored.
    pub fn visit_anyway(&mut self) {
        let Some(key) = self.model.active else { return };
        let Some((url, category)) = self.pages.get(&key).and_then(|p| p.blocked.clone()) else { return };
        if category != Category::Malware || !browser_core::prompts::stable(self.warning_shown, std::time::Instant::now()) {
            return;
        }
        let Some(profile) = self.model.profile_of(&self.core, key) else { return };
        let Some(host) = Url::parse(&url).ok().and_then(|u| browser_core::site::site_host(&u).map(str::to_owned)) else { return };
        let Some(rules) = self.core.profiles.borrow().get(&(key.private, profile)).map(|rt| rt.rules.clone()) else { return };
        rules.exceptions.borrow_mut().insert(host);
        self.load_again(key, &url);
    }
}

pub struct SetsChange {
    pub keep: Vec<Category>,
    pub read: bool,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::data::Memory;
    use crate::shell::Shell;

    #[test]
    fn a_malware_load_shows_the_warning_page_and_visit_anyway_lets_the_host_through() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let key = shell.new_tab(Some("https://ok.test/")).unwrap();
        shell.listed(key, "https://evil.test/x", "malware", false);
        assert_eq!(shell.pages[&key].blocked.as_ref().map(|(u, _)| u.as_str()), Some("https://evil.test/x"));
        shell.visit_anyway();
        assert!(shell.profile_props().unwrap().site_exceptions.is_empty(), "a press as the page appears is ignored");
        shell.warning_shown = Instant::now() - Duration::from_secs(5);
        shell.visit_anyway();
        assert_eq!(shell.profile_props().unwrap().site_exceptions, ["evil.test"]);
        assert!(shell.pages[&key].blocked.is_none(), "the page loads again");
        shell.listed(key, "https://adult.test/", "adult", true);
        assert!(shell.pages[&key].blocked.is_none(), "a refused pop-up keeps the notice");
    }

    #[test]
    fn visit_anyway_waits_from_when_a_background_tab_shows_its_warning() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let key = shell.new_tab(Some("https://ok.test/")).unwrap();
        let front = shell.new_tab(Some("https://front.test/")).unwrap();
        shell.listed(key, "https://evil.test/x", "malware", false);
        assert_eq!(shell.model.active, Some(front));
        shell.warning_shown = Instant::now() - Duration::from_secs(5);
        shell.activate(key);
        shell.visit_anyway();
        assert!(shell.profile_props().unwrap().site_exceptions.is_empty(), "a press as the tab comes to front is ignored");
    }
}
