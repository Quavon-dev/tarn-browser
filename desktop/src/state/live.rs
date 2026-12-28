// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the sidebar learns from pages the user opened: a live folder's items, the group of pull
//! requests, and the picture on a tab's hover card. Tarn makes no request for any of it.

use browser_core::live_folder;
use rune::Pixels;

use super::*;
use crate::web::Msg;

/// How wide a hover card's picture is drawn, in points.
pub const SHOT_WIDTH: f32 = 276.0;

/// The Developer profile keeps no page in the cache, so every load shows what the server has now.
fn clear_developer_cache(core: &super::Core, profile: (bool, Id)) {
    let profiles = core.profiles.borrow();
    let Some(rt) = profiles.get(&profile).filter(|rt| rt.profile.is_dev) else { return };
    rt.stores().for_each(crate::native::DataStore::clear_cache);
    if cfg!(target_os = "macos")
        && let Some(seat) = crate::web::seat(core, profile)
    {
        engine::osr::clear_cache(&seat);
    }
}

impl State {
    /// A tab's page finished loading.
    pub fn page_loaded(&mut self, key: TabKey, url: &str) {
        self.scroll_back(key);
        self.probe_article(key, url);
        let core = self.core.clone();
        if let Some(profile) = self.profile_of(key) {
            clear_developer_cache(&core, profile);
        }
        if self.model.note_page(&core, key, url) {
            self.model.reload_space(&core);
        }
        let Ok(url) = url::Url::parse(url) else { return };
        if live_folder::wanted(&self.model, &core, key, &url)
            && let Some(page) = self.pages.get(&key)
        {
            let send = self.engine.sink(key, |(page, items)| Msg::LiveItems(page, items));
            page.live_items(&url, move |page, items| send((page, items)));
        }
    }

    /// The items a live folder's own source page lists.
    pub fn fill_live_folders(&mut self, key: TabKey, page: &str, items: &str) {
        let core = self.core.clone();
        let Some(gone) = live_folder::apply(&mut self.model, &core, key, page, items) else { return };
        self.each_window(|s| gone.iter().for_each(|k| s.forget_tab(*k)));
        self.sync();
    }

    /// Asks for the address a folder's items come from.
    pub fn ask_live_source(&mut self, folder: Option<Id>) {
        let Some(folder) = folder.or_else(|| live_folder::active_folder(&self.model).map(|(id, _)| id)) else {
            return self.show_toast("Open a tab in a folder first");
        };
        if !live_folder::offered(&self.model) {
            return self.show_toast("A private space has no live folders");
        }
        self.ask(Command::LiveFolder, None, live_folder::source_of(&self.model, folder).map(|s| s.url().to_string()).unwrap_or_default());
        self.bar.live = Some(folder);
    }

    /// Makes the folder asked about live and opens its source, whose page fills it.
    pub(super) fn make_live(&mut self, typed: &str) -> bool {
        let Some(folder) = self.bar.live else { return false };
        let core = self.core.clone();
        let made = live_folder::make_live(&mut self.model, &core, folder, typed);
        if made {
            self.command = None;
            self.open_live_source(folder);
        }
        made
    }

    pub fn open_live_source(&mut self, folder: Id) {
        if let Some(source) = live_folder::source_of(&self.model, folder) {
            self.new_tab(source.url().as_str());
        }
    }

    pub fn stop_live(&mut self, folder: Id) {
        let core = self.core.clone();
        live_folder::stop(&mut self.model, &core, folder);
        self.sync();
    }

    /// Asks the page of the tab whose card opened for its picture: an awake one off screen, never
    /// a private one.
    pub(super) fn ask_shot(&mut self) {
        self.bar.shot = None;
        let Some(key) = self.bar.card.filter(|k| self.bar.previews && !k.private && !self.on_screen().contains(k)) else { return };
        if let Some(page) = self.pages.get(&key) {
            let send = self.engine.sink(key, Msg::Shot);
            page.thumbnail(SHOT_WIDTH, move |png| send(png));
        }
    }

    /// The picture arrived; one for a card that is gone is dropped, so none outlives its hover.
    pub fn took_shot(&mut self, key: TabKey, png: Option<Vec<u8>>) {
        if self.bar.card == Some(key) {
            self.bar.shot = png.and_then(|png| crate::swipe::page_rgba(&png)).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_live_folder_fills_only_from_its_own_source() {
        let mut s = fresh();
        s.new_folder(None);
        s.end_rename();
        let folder = s.model.folders[0].id;
        s.ask_live_source(Some(folder));
        s.submit_prompt("javascript:alert(1)");
        assert!(s.command.is_some(), "a refused address keeps the question open");
        s.submit_prompt("https://github.com/o/r/pulls");
        let source = s.model.active.unwrap();
        assert_eq!(s.active_tab().unwrap().host, "github.com");
        let items = "page\nhttps://github.com/o/r/pull/7\tFix it\nhttps://evil.test/pull/8\tNo";
        s.fill_live_folders(source, "https://other.test/", items);
        assert!(s.model.folder_contents(folder).0.is_empty());
        s.fill_live_folders(source, "https://github.com/o/r/pulls", items);
        let inside = s.model.folder_contents(folder).0;
        assert_eq!(inside.len(), 1);
        assert!(s.model.unread(inside[0]));
        s.select_key(inside[0]);
        s.model.active = None;
        assert!(!s.model.unread(inside[0]), "opened once, it is read");
        s.stop_live(folder);
        assert!(live_folder::source_of(&s.model, folder).is_none() && s.model.folder_contents(folder).0.len() == 1);
    }

    #[test]
    fn pull_requests_group_only_when_the_user_asked_for_it() {
        let mut s = fresh();
        s.new_tab("https://github.com/o/r/pull/1");
        s.page_loaded(s.model.active.unwrap(), "https://github.com/o/r/pull/1");
        assert!(s.model.groups.is_empty());
        s.set_tab_look(browser_core::prefs::PULL_REQUEST_GROUP, true);
        s.new_tab("https://github.com/o/r/pull/2");
        s.page_loaded(s.model.active.unwrap(), "https://github.com/o/r/pull/2");
        assert_eq!(s.model.groups.len(), 1);
    }
}
