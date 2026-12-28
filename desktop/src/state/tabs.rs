// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use browser_core::closed::{Closed, ClosedTab};
use rune::Tx;

impl State {
    pub(super) fn save_place(&mut self) {
        if self.model.agent_profile.is_some() || self.mini.is_some() {
            return;
        }
        let Some(space) = self.model.current_space().filter(|s| self.open && !s.private) else { return };
        let place = browser_core::windows::saved_place(space.private, Some(space.space.id), self.model.active.filter(|k| !k.private).map(|k| k.id));
        if self.window.id != 0 && place == (self.window.space_id, self.window.active_tab_id) {
            return;
        }
        let mut next = self.window.clone();
        (next.space_id, next.active_tab_id) = place;
        if next.id == 0 {
            if let Ok(created) = self.core.disk.create_window(&next) {
                self.window = created;
            }
        } else if self.core.disk.update_window(&next).is_ok() {
            self.window = next;
        }
    }

    pub fn save_recent(&mut self) {
        self.model.save_recent(&self.core.disk, self.prefs.keep_closed && self.prefs.keep_history);
    }

    pub fn close_tab(&mut self, key: TabKey) {
        self.haptic(Haptic::TabClosed);
        self.close_keys(vec![key], None);
    }

    /// Closes a tab a page opened that has nothing left to show, without Undo, and goes back to its
    /// opener; false for any other tab, which stays.
    pub fn close_popup(&mut self, key: TabKey) -> bool {
        let previous = browser_core::prefs::CLOSE_SELECTS_PREVIOUS.on(&self.core.disk);
        let Some(next) = self.model.after_popup(&self.core, key, previous) else { return false };
        let next = self.splits.heir(key, &[key]).or(next);
        if self.core.store(key.private).delete_tab(key.id).is_err() {
            return false;
        }
        self.forget_tab(key);
        self.after_removal(&[key], next);
        true
    }

    /// Closes tabs together; the toast, Undo and Reopen bring them back together.
    pub fn close_batch(&mut self, keys: Vec<TabKey>) {
        self.close_keys(keys, None);
    }

    /// Closes unpinned tabs and puts pinned ones to sleep; `group` is the group closed with them.
    pub(super) fn close_keys(&mut self, keys: Vec<TabKey>, group: Option<browser_core::closed::ClosedGroup>) {
        let Some(space) = self.model.current_space() else { return };
        let (private, space_id, profile_id) = (space.private, space.space.id, space.space.profile_id);
        let next = self.after_closing(&keys);
        let mut tabs = Vec::new();
        let mut removed = Vec::new();
        for key in keys {
            self.keep_page_state(key);
            let Some(t) = self.model.tab(key) else { continue };
            if t.kind == TabKind::Ephemeral {
                let db = self.core.store(private);
                let state = browser_core::tabs::kept_page_state(&self.core, key, self.model.level_for(&self.core, key, &t.url));
                let group = t.group_id.and_then(|id| Some((id, self.model.groups.iter().find(|g| g.id == id)?.name.clone())));
                let link = Some(browser_core::tabs::link_opener(&self.core, key).into());
                if db.delete_tab(key.id).is_err() {
                    continue;
                }
                tabs.push(ClosedTab { url: t.url.clone(), title: t.title.clone(), position: t.position, group, state, web_engine: t.web_engine, link });
                self.forget_tab(key);
            } else {
                self.drop_page(key);
                self.splits.leave(key);
                self.model.lifecycle.remove(key);
            }
            removed.push(key);
        }
        if !tabs.is_empty() && !self.model.burner_shown() && self.model.agent_profile.is_none() {
            let (count, grouped) = (tabs.len(), group.is_some());
            let serial = self.model.push_closed(Closed { private, profile_id, space_id, tabs, group });
            if !private {
                self.save_recent();
            }
            if count > 1 {
                self.offer(browser_core::toast::closed(grouped, count), "Undo", move |s: &mut State, _| s.reopen(Some(serial)));
            }
        }
        self.after_removal(&removed, next);
    }

    /// Drops what the shell keeps of a tab that is gone from its space.
    pub fn forget_tab(&mut self, key: TabKey) {
        self.drop_page(key);
        self.splits.leave(key);
        self.model.lifecycle.remove(key);
        self.live.remove(&key);
    }

    /// The tab to show once `keys` are gone: a pane of the same split first, then the neighbour.
    /// Asked before they go, while the sidebar's order still has them.
    pub(super) fn after_closing(&self, keys: &[TabKey]) -> Option<TabKey> {
        let active = self.model.active.filter(|k| keys.contains(k))?;
        self.splits.heir(active, keys).or_else(|| self.model.close_neighbour(active, keys, browser_core::prefs::CLOSE_SELECTS_PREVIOUS.on(&self.core.disk)))
    }

    pub(super) fn after_removal(&mut self, keys: &[TabKey], next: Option<TabKey>) {
        let gone = self.model.active.is_some_and(|k| keys.contains(&k));
        self.model.reload_space(&self.core);
        if !gone {
            return self.sync();
        }
        self.model.active = None;
        if let Some(key) = next.filter(|k| !keys.contains(k) && self.model.tab(*k).is_some()) {
            self.select_key(key);
        } else if self.model.burner_shown() {
            // The burner's last tab closed: back to where it was opened from, which burns it.
            self.switch_space(self.model.way_back(self.burner_from));
        } else {
            self.sync();
            self.focus_start();
        }
    }

    /// Opens a throwaway space at Strict with a website store of its own; leaving it or closing its
    /// last tab deletes everything of it.
    pub fn open_burner(&mut self) {
        if !self.model.burner_shown() {
            let from = self.model.current_space().map(|s| (s.private, s.space.id));
            let Some(ix) = self.model.open_burner(&self.core) else { return };
            self.burner_from = from;
            self.switch_space(ix);
        }
        self.new_tab_key();
    }

    /// Burns the burner once another space shows.
    pub(super) fn burn_left(&mut self) {
        if self.model.burner.is_none() || self.model.burner_shown() {
            return;
        }
        for key in self.model.burner_tabs(&self.core) {
            self.forget_tab(key);
        }
        let burned = self.model.burner_profile();
        self.forget_transfers(|p| Some(p) == burned);
        if let Some(profile) = self.model.burn(&self.core) {
            self.icons.retain(|(p, _), _| *p != (true, profile));
            self.icons_loaded.retain(|p| *p != (true, profile));
            self.history.take();
        }
    }

    pub fn close_others(&mut self, key: TabKey) {
        self.close_batch(browser_core::sidebar::other_unpinned(&self.model, key));
    }

    /// Copies the tab's address; a clean one counts what it lost on the Shield card.
    pub fn copy_link(&mut self, key: TabKey, clean: bool, tx: &mut Tx) {
        let Some(url) = self.model.tab(key).map(|t| t.url.clone()) else { return };
        let (url, removed) = if clean { shield::url_clean::clean_link(&url) } else { (url, 0) };
        if let Some((private, profile)) = self.profile_of(key).filter(|(private, id)| removed > 0 && self.core.keeps_records(*private, *id)) {
            let host = url::Url::parse(&url).ok();
            let host = host.as_ref().and_then(browser_core::site::site_host);
            self.core.store(private).count(profile, store::Counter::TrackingParams, removed, host).ok();
        }
        self.copy_url(url, tx);
        self.show_toast(browser_core::toast::link_copied(removed));
    }

    pub fn close_duplicates(&mut self) {
        let private = self.model.private();
        let ids = browser_core::tabs::duplicates(&self.model.tabs, self.model.active.map(|k| k.id), |t| t.url.clone());
        self.close_batch(ids.into_iter().map(|id| TabKey { private, id }).collect());
    }

    pub fn sleep_others(&mut self, key: TabKey) {
        self.sleep(self.pages.keys().copied().filter(|k| *k != key && self.model.tab(*k).is_some()).collect());
    }

    pub fn move_to_space(&mut self, key: TabKey, ix: usize) {
        let Some(t) = self.model.tab(key) else { return };
        let next = self.after_closing(&[key]);
        if self.model.move_targets(&self.core, key).contains(&ix) && self.model.move_to_space(&self.core, key, ix, &t.url) {
            self.forget_tab(key);
            self.after_removal(&[key], next);
        }
    }

    pub fn rename_tab(&mut self, key: TabKey, typed: &str) {
        let Some(t) = self.model.tab(key) else { return };
        let title = browser_core::tabs::custom_title(typed, &t.title);
        self.core.store(key.private).set_tab_custom_title(key.id, &title).ok();
        self.model.reload_space(&self.core);
        self.sync();
    }

    pub fn pinned_url(&mut self, key: TabKey, set: bool) {
        let Some(t) = self.model.tab(key).filter(|t| t.kind != TabKind::Ephemeral) else { return };
        if set {
            if browser_core::tabs::link_opener(&self.core, key).is_some() {
                return self.show_toast("The page has not loaded yet, so it was not set as the pinned page");
            }
            self.core.store(key.private).set_pinned_url(key.id, &t.url).ok();
            self.model.reload_space(&self.core);
            self.sync();
        } else if let Some(url) = self.model.return_url(key, &t.url) {
            self.select_key(key);
            self.load_in(key, url.as_str());
        }
    }

    pub fn reopen_tab(&mut self) {
        self.reopen(None);
    }

    pub fn reopen(&mut self, serial: Option<u64>) {
        let entry = match serial {
            Some(serial) => self.model.closed_tabs.take(serial, &self.model.spaces),
            None => self.model.closed_tabs.pop(&self.model.spaces),
        };
        let Some((ix, closed)) = entry else { return };
        if !closed.private {
            self.save_recent();
        }
        let Some(id) = closed.restore(&self.core) else { return };
        self.raise_private(ix, self.model.profile());
        self.model.switch_space(&self.core, ix);
        self.select_key(TabKey { private: closed.private, id });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Command;
    use crate::state::tests::fresh;
    use crate::views::run_command;

    #[test]
    fn a_copy_of_a_tab_goes_below_it_into_its_group_and_engine() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.new_group(Some(key));
        browser_core::tabs::set_web_engine(&s.core, key, Some(WebEngine::Chromium)).unwrap();
        s.new_tab("https://b.test/");
        s.duplicate(key);
        let copy = s.model.active.unwrap();
        let (of, tab) = (s.model.tab(key).unwrap(), s.model.tab(copy).unwrap());
        assert_eq!((tab.url.as_str(), tab.web_engine, tab.group_id), ("https://a.test/", of.web_engine, of.group_id));
        assert!(tab.group_id.is_some());
        let order: Vec<_> = s.model.tabs.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(order, ["https://a.test/", "https://a.test/", "https://b.test/"]);
    }

    #[test]
    fn a_pop_up_with_nothing_left_to_show_closes_and_goes_back_to_its_opener() {
        use engine::Event;
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let opener = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        s.select_key(opener);
        for end in [Event::OnlyDownloaded, Event::Closed] {
            let url = url::Url::parse("https://files.test/a.zip").unwrap();
            crate::web::kit_event(&mut s, opener, Event::OpenTab { url, from: None, background: false, split: false });
            let popup = s.model.active.unwrap();
            assert!(popup != opener);
            crate::web::kit_event(&mut s, popup, end);
            assert!(s.model.active == Some(opener) && s.model.tab(popup).is_none() && s.toast.is_none());
        }
        crate::web::kit_event(&mut s, opener, Event::OnlyDownloaded);
        assert!(s.model.tab(opener).is_some(), "the user's own tab stays");
    }

    #[test]
    fn a_copied_link_counts_what_it_lost() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.core.disk.update_tab_page(key.id, "https://a.test/?utm_source=x&id=1", "").unwrap();
        s.model.reload_space(&s.core);
        s.copy_link(key, true, &mut Tx::default());
        let (_, profile) = s.model.profile().unwrap();
        assert_eq!(s.core.disk.shield_stats(profile).unwrap().tracking_params, 1);
    }

    #[test]
    fn the_layout_library_and_notification_have_commands() {
        let mut s = fresh();
        let mut tx = Tx::default();
        run_command(&mut s, Command::TabsOnTop, &mut tx);
        assert_eq!(s.layout, Layout::TopTabs);
        run_command(&mut s, Command::TabsOnTop, &mut tx);
        assert!(s.layout == Layout::Sidebar && s.sidebar);
        run_command(&mut s, Command::GesturesBar, &mut tx);
        assert!(s.layout == Layout::Gestures && !s.docked());
        run_command(&mut s, Command::GesturesBar, &mut tx);
        assert!(s.docked());
        run_command(&mut s, Command::GesturesBar, &mut tx);
        run_command(&mut s, Command::ToggleSidebar, &mut tx);
        assert!(s.docked(), "the sidebar comes back");
        run_command(&mut s, Command::ShowDownloads, &mut tx);
        run_command(&mut s, Command::ShowLibrary, &mut tx);
        assert!(s.library.shelf.is_none());
        run_command(&mut s, Command::ShowLibrary, &mut tx);
        assert_eq!(s.library.shelf, Some(crate::library::Shelf::Downloads), "back where it was left");
        s.offer("Closed", "Undo", |s, _| s.show_toast("undone"));
        run_command(&mut s, Command::ToastAction, &mut tx);
        assert!(s.toast.is_some_and(|t| t.names_action().is_none()));
    }
}
