// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Find in Tabs (⇧⌘F): the command bar lists the space's tabs whose title or address holds the
//! text, and at the top the places in awake pages that do, read in the engine's isolated world.

use std::time::{Duration, Instant};

use browser_core::find::{TYPING_DELAY, insert_text_rows, named};
use browser_core::tabs::TabKey;
use rune::TextEdit;
use shield::ShieldLevel;

use crate::state::{Pick, State};

#[derive(Default)]
pub struct Search {
    pub picks: Vec<Pick>,
    query: String,
    text_rows: usize,
    /// When the pages are asked, once the typing pauses.
    ask_at: Option<Instant>,
}

impl State {
    pub fn open_find_in_tabs(&mut self) {
        self.open_command();
        self.find_tabs = Some(Search::default());
    }

    /// Lists the tabs named by what is typed now; rows of the last query never stay.
    pub fn search_tabs(&mut self) {
        let Some(query) = self.command.as_ref().map(|e| e.text.trim().to_owned()).filter(|_| self.find_tabs.is_some()) else { return };
        let title = |t: &store::Tab| browser_core::command::display_title(&t.custom_title, &t.title, &t.url);
        let picks = named(&self.model.tabs, &query, title).into_iter().map(|t| Pick::Tab(self.model.key(t))).collect();
        let ask_at = (!query.is_empty()).then(|| Instant::now() + TYPING_DELAY);
        self.find_tabs = Some(Search { picks, query, text_rows: 0, ask_at });
    }

    /// Asks the awake pages once the typing paused, and finds in a page opened from here once it is
    /// loaded; how long until there is something to do.
    pub fn poll_find_tabs(&mut self) -> Option<Duration> {
        if self.command.is_none() {
            self.find_tabs = None;
        }
        if let Some((key, query)) = self.find_after.take_if(|(k, _)| self.model.active != Some(*k) || ready(&self.pages, &self.live, *k))
            && self.model.active == Some(key)
        {
            self.find = Some(focused(query));
            crate::views::find_step(self, true, false);
        }
        let search = self.find_tabs.as_mut()?;
        let left = search.ask_at?.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        search.ask_at = None;
        let query = search.query.clone();
        // No script of Tarn's runs on a Lockdown page; such a tab is found by title and address only.
        let open = |k: &TabKey| self.model.tab(*k).is_some_and(|t| self.model.level_for(&self.core, *k, &t.url) != ShieldLevel::Lockdown);
        for (key, page) in self.pages.iter().filter(|(k, _)| open(k)) {
            page.find_text(&self.engine, *key, &query);
        }
        None
    }

    /// A page's answer: its matches go above the tabs found by name.
    pub fn found_in_tab(&mut self, key: TabKey, query: &str, found: Vec<String>) {
        if self.model.tab(key).is_none() {
            return;
        }
        if let Some(search) = self.find_tabs.as_mut().filter(|s| s.query == query) {
            let rows = found.iter().map(|t| Pick::Text(key, query.to_owned(), browser_core::text::bounded_title(t))).collect();
            insert_text_rows(&mut search.picks, &mut self.picked, &mut search.text_rows, rows);
        }
    }

    /// Shows the tab with the find bar on `query`; a tab asleep or loading is searched once loaded.
    pub fn find_text_in(&mut self, key: TabKey, query: String) {
        self.select_key(key);
        self.find_after = Some((key, query));
    }
}

fn ready(pages: &std::collections::HashMap<TabKey, crate::web::Page>, live: &std::collections::HashMap<TabKey, crate::state::Live>, key: TabKey) -> bool {
    pages.get(&key).is_some_and(|p| p.osr().is_some() || p.webkit().is_some()) && live.get(&key).is_none_or(|l| !l.loading)
}

fn focused(query: String) -> TextEdit {
    let end = query.len();
    let mut edit = TextEdit::new(query);
    edit.set_selection(0, end);
    edit.focused = true;
    edit
}
