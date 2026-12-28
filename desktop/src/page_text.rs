// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pages found by what they said: once the user turns it on, the start of a visited page's text is
//! kept with its visit on this device, and suggestions match it too.

use std::time::{Duration, Instant};

use browser_core::prefs::HISTORY_TEXT;
use browser_core::suggest::{TEXT_SEARCH_DELAY, TextMatches, searches_text};
use browser_core::tabs::TabKey;
use shield::ShieldLevel;
use store::{HistoryEntry, Id};
use url::Url;

use crate::state::State;
use crate::web::Msg;

const MAX_MATCHES: usize = 3;

#[derive(Default)]
pub struct Search {
    found: TextMatches,
    asked: Option<(Id, String, Instant)>,
}

impl State {
    /// Reads the page just recorded as `visit`. Only after a full load: a same-document visit would
    /// read the previous route's text.
    pub fn keep_page_text(&self, key: TabKey, url: &str) {
        let visit = self.live.get(&key).and_then(|l| l.visit);
        let (Some((false, profile)), Some(visit), Ok(at), Some(page)) = (self.profile_of(key), visit, Url::parse(url), self.pages.get(&key)) else { return };
        if !HISTORY_TEXT.on(&self.core.disk) || self.model.level_for(&self.core, key, url) == ShieldLevel::Lockdown {
            return;
        }
        let (send, url) = (self.engine.sink(key, |(profile, visit, url, text)| Msg::PageText(profile, visit, url, text)), url.to_owned());
        let done = move |_, text| send((profile, visit, url.clone(), text));
        if let Some(v) = page.osr() {
            v.page_text(&at, store::MAX_HISTORY_TEXT, done);
        } else if let Some(v) = page.webkit() {
            v.page_text(&at, store::MAX_HISTORY_TEXT, done);
        }
    }

    pub fn store_page_text(&self, profile: Id, visit: Id, url: &str, text: &str) {
        if !text.is_empty() && HISTORY_TEXT.on(&self.core.disk) {
            self.core.disk.set_history_text(profile, visit, url, store::clip_history_text(text)).ok();
        }
    }

    pub fn forget_page_text(&mut self) {
        self.core.disk.clear_history_text().ok();
        self.page_text = Search::default();
    }

    /// The profile and the words being typed, while they search page text.
    fn text_query(&self) -> Option<(Id, String)> {
        let (private, profile) = self.model.profile()?;
        let edit = self.command.as_ref().or(self.address.as_ref()).unwrap_or(&self.start);
        let query = edit.text.trim().to_lowercase();
        let searches = !private && self.prefs.suggestions && self.find_tabs.is_none() && searches_text(&query) && !query.starts_with('>');
        (searches && HISTORY_TEXT.on(&self.core.disk)).then_some((profile, query))
    }

    pub fn text_matches(&self, query: &str) -> &[HistoryEntry] {
        self.model.profile().filter(|(private, _)| !private).and_then(|(_, profile)| self.page_text.found.get(profile, query)).unwrap_or_default()
    }

    /// Searches once the typing pauses; whether there is something new to show, and how long until
    /// there is something to do.
    pub fn poll_page_text(&mut self) -> (bool, Option<Duration>) {
        let Some((profile, query)) = self.text_query() else {
            self.page_text = Search::default();
            return (false, None);
        };
        if self.page_text.found.get(profile, &query).is_some() {
            return (false, None);
        }
        let since = match &self.page_text.asked {
            Some((p, q, at)) if *p == profile && *q == query => *at,
            _ => Instant::now(),
        };
        let left = TEXT_SEARCH_DELAY.saturating_sub(since.elapsed());
        if !left.is_zero() {
            self.page_text.asked = Some((profile, query, since));
            return (false, Some(left));
        }
        let found = self.core.disk.search_history_text(profile, &query, MAX_MATCHES).unwrap_or_default();
        let any = !found.is_empty();
        self.page_text.found.put(profile, &query, found);
        self.page_text.asked = None;
        (any, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Pick, tests::fresh};

    #[test]
    fn a_page_is_found_by_what_it_said_only_while_the_switch_is_on() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.record_visit(key, "https://recipes.test/", "Dinner");
        let ((_, profile), visit) = (s.profile_of(key).unwrap(), s.live[&key].visit.unwrap());
        let finds = |s: &mut State, words: &str| {
            s.open_command();
            s.command = Some(rune::TextEdit::new(words));
            s.poll_page_text();
            std::thread::sleep(TEXT_SEARCH_DELAY);
            s.poll_page_text();
            s.results(words).iter().any(|p| matches!(p, Pick::Visit(url, _) if url == "https://recipes.test/"))
        };
        s.store_page_text(profile, visit, "https://recipes.test/", "A soup of roasted pumpkin");
        assert!(!finds(&mut s, "pumpkin"), "off until the user turns it on");
        s.set_switch(HISTORY_TEXT, true);
        s.store_page_text(profile, visit, "https://recipes.test/", "A soup of roasted pumpkin");
        assert!(finds(&mut s, "Pumpkin"));
        assert!(!finds(&mut s, "aubergine"));
        s.set_switch(HISTORY_TEXT, false);
        s.set_switch(HISTORY_TEXT, true);
        assert!(!finds(&mut s, "pumpkin"), "turning it off forgets what was kept");
    }
}
