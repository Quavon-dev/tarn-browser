// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::sidebar as bar;
use browser_core::tab_menu::{self, Command};
use browser_core::tabs::TabKey;
use store::Id;

use crate::data::Platform;
use crate::shell::{Effect, Shell};

impl<D: Platform> Shell<D> {
    /// What the tab's menu offers, for the sidebar's menu and the Tabs sheet's.
    pub fn tab_menu(&self, key: TabKey, split_view: bool) -> Option<tab_menu::Tab> {
        let t = self.model.tab(key)?;
        Some(tab_menu::Tab {
            kind: t.kind,
            foreign: self.model.foreign(key),
            active: self.model.active == Some(key),
            has_link: self.web_link_of(key).is_some(),
            engine: None,
            split: self.splits.menu(self.model.active, key),
            split_view,
            burner: self.model.burner_shown(),
            custom_title: !t.custom_title.is_empty(),
            drift: self.return_url(key).and_then(|u| u.host_str().map(browser_core::text::bounded_title)),
            drifted: self.model.pinned_drift(key, &self.tab_url(key)).is_some(),
            grouped: t.group_id.is_some(),
            muted: self.can_mute(key).then(|| self.tab_muted(key)),
            sleepable: self.sleepable(key),
            sleep_others: self.model.other_tabs(key).into_iter().any(|k| self.sleepable(k)),
            others: !bar::other_unpinned(&self.model, key).is_empty(),
            below: !bar::tabs_below(&self.model, key).is_empty(),
            spaces: if self.in_burner() { Vec::new() } else { self.move_targets(key) },
            groups: self.model.groups.iter().filter(|g| Some(g.id) != t.group_id).map(|g| (g.id, g.name.clone())).collect(),
        })
    }

    /// Runs a tab menu command that only changes the shell; the layout runs the rest (Open, Copy
    /// Link, Rename, Bookmark, Reload) and false says it has to.
    pub fn run_tab_command(&mut self, key: TabKey, command: Command) -> (bool, Vec<Effect>) {
        match command {
            Command::Duplicate => {
                self.open_copy(key);
            }
            Command::Split => self.split_with(key),
            Command::LeaveSplit => self.leave_split(key),
            Command::TogglePin => self.toggle_pin(key),
            Command::ToggleTile => {
                bar::toggle_tile(&mut self.model, &self.core, key);
            }
            Command::ToggleMute => return (true, self.toggle_site_muted(key)),
            Command::ResetTitle => {
                self.core.store(key.private).set_tab_custom_title(key.id, "").ok();
                self.model.reload_space(&self.core);
            }
            Command::MoveToSpace(ix) => {
                self.move_tab(key, ix);
            }
            Command::AddToGroup(id) => {
                bar::set_group(&mut self.model, &self.core, key, Some(id));
            }
            Command::NewGroup => {
                bar::new_group(&mut self.model, &self.core, Some(key));
            }
            Command::RemoveFromGroup => {
                bar::set_group(&mut self.model, &self.core, key, None);
            }
            Command::Sleep => self.sleep_tabs(vec![key]),
            Command::SleepOthers => self.sleep_tabs(self.model.other_tabs(key)),
            Command::Unload => self.unload_tab(key),
            Command::Close => self.close_or_unload(key),
            Command::CloseOthers => self.close_many(&bar::other_unpinned(&self.model, key)),
            Command::CloseBelow => self.close_many(&bar::tabs_below(&self.model, key)),
            Command::ReturnToPinned => self.return_to_pinned(key),
            Command::SetPinnedUrl => self.set_pinned_url(key),
            Command::Reload | Command::Open | Command::CopyLink | Command::CopyCleanLink | Command::Bookmark | Command::Rename => return (false, Vec::new()),
            Command::RotateSplit => {
                self.splits.rotate(key);
            }
            Command::CloseSplit => {
                self.splits.close(key);
            }
            Command::SwitchEngine => {}
        }
        (true, Vec::new())
    }

    pub fn sleepable(&self, key: TabKey) -> bool {
        bar::sleepable(&self.model, &self.splits, key, self.visible_tabs().contains(&key))
    }

    pub fn sleep_tabs(&mut self, keys: Vec<TabKey>) {
        for key in keys.into_iter().filter(|k| self.sleepable(*k)).collect::<Vec<_>>() {
            self.sleep(key);
        }
    }

    pub fn can_sleep_inactive(&self) -> bool {
        self.model.lifecycle.live().any(|k| self.sleepable(k))
    }

    pub fn sleep_inactive_tabs(&mut self) {
        let keys = self.model.lifecycle.live().collect();
        self.sleep_tabs(keys);
    }

    /// The Tabs sheet's tabs (`Model::open_tab_order`), each group's first tab with the group's id and name.
    pub fn sheet_order(&self) -> Vec<(TabKey, Option<(Id, String)>)> {
        let mut seen = std::collections::HashSet::new();
        let mut heading = |key| {
            let id = self.model.tab(key)?.group_id.filter(|id| seen.insert(*id))?;
            self.model.groups.iter().find(|g| g.id == id).map(|g| (g.id, g.name.clone()))
        };
        self.model.open_tab_order().into_iter().map(|k| (k, heading(k))).collect()
    }

    /// Renames a group (`folder` false) or folder, or folds a group; an empty name changes nothing.
    pub fn edit_group(&mut self, folder: bool, id: Id, name: Option<&str>, collapsed: Option<bool>) {
        let name = name.map(browser_core::text::bounded_title).filter(|n| !n.trim().is_empty());
        let store = self.core.store(self.model.private());
        let saved = if folder {
            name.filter(|_| self.model.folders.iter().any(|f| f.id == id)).map(|name| store.rename_folder(id, &name))
        } else {
            let group = self.model.groups.iter().find(|g| g.id == id);
            group.map(|g| store.update_group(id, name.as_deref().unwrap_or(&g.name), collapsed.unwrap_or(g.collapsed)))
        };
        if saved.is_some_and(|saved| saved.is_ok()) {
            self.model.reload_space(&self.core);
        }
    }

    /// Gives a group (`folder` false) or folder one listed symbol or one emoji, or none for "".
    pub fn set_icon(&mut self, folder: bool, id: Id, icon: &str) {
        let store = self.core.store(self.model.private());
        let saved = if folder { browser_core::icon::set_folder(store, id, icon) } else { browser_core::icon::set_group(store, id, icon) };
        match saved {
            Ok(()) => {
                self.model.reload_space(&self.core);
            }
            Err(_) => self.toast_as(browser_core::toast::Tone::Warning, "Use one emoji or a listed symbol".to_owned()),
        }
    }

    pub fn rename_tab(&mut self, key: TabKey, typed: &str) {
        let page = self.page_shown_title(key);
        bar::rename_tab(&mut self.model, &self.core, key, typed, &page);
    }

    /// The profile's recently closed tabs, newest first: serial, title and address.
    pub fn recently_closed(&self) -> Vec<(u64, String, String)> {
        self.model.profile().map(|(private, profile)| self.model.closed_tabs.recent(private, profile)).unwrap_or_default()
    }

    pub fn reopen_chosen(&mut self, serial: u64) -> bool {
        let Some((ix, closed)) = self.model.closed_tabs.take(serial, &self.model.spaces) else { return false };
        self.restore_closed(ix, closed)
    }
}

#[cfg(test)]
mod tests {
    use browser_core::tab_menu::Command;

    use crate::data::Memory;
    use crate::shell::Shell;

    #[test]
    fn sleep_tab_spares_the_tab_on_screen() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Shell::<Memory>::open(dir.path());
        let first = s.new_tab(Some("https://a.test/")).unwrap();
        let shown = s.new_tab(Some("https://b.test/")).unwrap();
        assert!(s.sleepable(first) && !s.sleepable(shown) && s.can_sleep_inactive());
        s.sleep_inactive_tabs();
        assert!(s.model.lifecycle.live().eq([shown]));
        assert!(!s.can_sleep_inactive());
    }

    #[test]
    fn the_sheet_lists_a_collapsed_group_under_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Shell::<Memory>::open(dir.path());
        let loose = s.new_tab(Some("https://a.test/")).unwrap();
        let (first, second) = (s.new_tab(Some("https://b.test/")).unwrap(), s.new_tab(Some("https://c.test/")).unwrap());
        let group = browser_core::sidebar::new_group(&mut s.model, &s.core, Some(first)).unwrap();
        browser_core::sidebar::set_group(&mut s.model, &s.core, second, Some(group));
        let name = s.model.groups[0].name.clone();
        s.core.store(false).update_group(group, &name, true).unwrap();
        s.model.reload_space(&s.core);
        let order = s.sheet_order();
        let at = |k| order.iter().position(|(o, _)| *o == k).unwrap();
        let (lead, next) = (at(first).min(at(second)), at(first).max(at(second)));
        assert_eq!((order[lead].1.clone(), order[next].1.clone()), (Some((group, name)), None), "a collapsed group's tabs stay listed");
        assert_eq!(next, lead + 1);
        assert_eq!(order[at(loose)].1, None);
    }

    #[test]
    fn a_chosen_closed_tab_is_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Shell::<Memory>::open(dir.path());
        s.new_tab(Some("https://a.test/"));
        let gone = s.new_tab(Some("https://b.test/")).unwrap();
        let tabs = s.model.tabs.len();
        s.run_tab_command(gone, Command::Close);
        let closed = s.recently_closed();
        assert_eq!(closed.iter().map(|c| c.2.as_str()).collect::<Vec<_>>(), ["https://b.test/"]);
        assert!(s.reopen_chosen(closed[0].0));
        assert!(s.recently_closed().is_empty());
        assert_eq!(s.model.tabs.len(), tabs);
    }
}
