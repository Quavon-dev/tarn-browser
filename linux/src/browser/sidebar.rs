// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::bookmarks::{SidebarRow, sidebar_rows};
use browser_core::prefs;
use browser_core::sidebar::ChatRow;
use store::Id;

use super::Browser;

impl Browser {
    /// Whether the sidebar holds the address field; its top row keeps the navigation in every design.
    pub fn sidebar_chrome(&self) -> bool {
        self.pref(prefs::SIDEBAR_TOOLBAR) && self.tab_placement == browser_core::layout::TabPlacement::Side
    }

    /// The profile whose sidebar shows today's events: the calendar is on there, and never in a
    /// private space or a burner tab (S36).
    pub fn calendar_profile(&self) -> Option<Id> {
        let (private, profile) = self.model.profile().filter(|(private, _)| !private && !self.model.burner_shown())?;
        let rev = self.core.disk.settings_changes();
        let on = match self.calendar_shown.get() {
            Some((p, r, on)) if p == profile && r == rev => on,
            _ => {
                let on = browser_core::calendar::shown(&self.core.disk, profile, private);
                self.calendar_shown.set(Some((profile, rev, on)));
                on
            }
        };
        on.then_some(profile)
    }

    /// The profile's latest chats, while its AI is on, it is not private and the sidebar shows them.
    pub fn sidebar_chats(&self) -> Option<Vec<ChatRow>> {
        if !self.pref(prefs::SIDEBAR_CHATS) {
            return None;
        }
        self.chat_rows.borrow_mut().rows(&self.model, &self.core, browser_core::now()).map(<[_]>::to_vec)
    }

    pub fn sidebar_bookmarks(&self) -> Option<Vec<SidebarRow>> {
        self.bookmark_folders_open.borrow_mut().shown(self.model.profile());
        let rows = self.read_sidebar_bookmarks();
        if rows.as_ref().is_none_or(Vec::is_empty) {
            self.sidebar_marks.take();
        }
        rows
    }

    fn read_sidebar_bookmarks(&self) -> Option<Vec<SidebarRow>> {
        let (private, profile) = self.model.profile().filter(|_| self.pref(prefs::SIDEBAR_BOOKMARKS))?;
        let signature = self.core.store(private).bookmarks_signature(profile).ok().filter(|(count, _)| *count > 0)?;
        if !self.bookmarks_open {
            return Some(Vec::new());
        }
        let mut cache = self.sidebar_marks.borrow_mut();
        if cache.as_ref().is_none_or(|(of, seen, _)| *of != (private, profile) || *seen != signature) {
            *cache = Some(((private, profile), signature, self.bookmarks()));
        }
        cache.as_ref().map(|(_, _, marks)| sidebar_rows(marks, self.bookmark_folders_open.borrow_mut().shown(Some((private, profile)))))
    }

    pub fn toggle_bookmark_folder(&mut self, id: Id) {
        let folders = self.bookmark_folders_open.get_mut();
        folders.shown(self.model.profile());
        folders.toggle(id);
    }
}

#[cfg(test)]
mod tests {
    use browser_core::prefs;
    use serde_json::json;

    use crate::browser::Browser;

    #[test]
    fn a_new_window_puts_the_toolbar_in_the_sidebar_and_tabs_on_top_take_it_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        assert!(b.sidebar_chrome() && b.pref(prefs::SIDEBAR_CARDS));
        b.set_pref(prefs::SIDEBAR_TOOLBAR, false);
        assert!(!b.sidebar_chrome() && b.pref(prefs::SIDEBAR_CARDS), "the sidebar keeps its cards with the toolbar above the page");
        b.set_pref(prefs::SIDEBAR_TOOLBAR, true);
        b.place_tabs(browser_core::layout::TabPlacement::Top);
        assert!(!b.sidebar_chrome(), "tabs on top keep the toolbar above the page");
    }

    #[test]
    fn an_earlier_compact_toolbar_choice_keeps_the_toolbar_above_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let b = Browser::open(dir.path());
        b.core.disk.set_setting(prefs::COMPACT_TOOLBAR.key, "on").unwrap();
        assert!(!b.sidebar_chrome());
        assert!(b.pref(prefs::SIDEBAR_CARDS) && b.pref(prefs::SIDEBAR_CHATS), "the sidebar is the same with every toolbar");
    }

    #[test]
    fn bookmarks_show_folded_until_opened_and_go_with_their_switch() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        assert_eq!(b.sidebar_bookmarks(), None, "a profile without bookmarks shows no section");
        let (_, profile) = b.model.profile().unwrap();
        let folder = b.core.disk.add_bookmark(profile, None, None, "Work", 1).unwrap().id;
        b.core.disk.add_bookmark(profile, Some(folder), Some("https://a.test/"), "A", 1).unwrap();
        assert_eq!(b.sidebar_bookmarks(), Some(Vec::new()), "the section starts folded");
        b.bookmarks_open = true;
        assert_eq!(b.sidebar_bookmarks().unwrap().len(), 1);
        b.toggle_bookmark_folder(folder);
        assert_eq!(b.sidebar_bookmarks().unwrap().len(), 2);
        std::thread::sleep(std::time::Duration::from_millis(2));
        b.core.disk.add_bookmark(profile, None, Some("https://b.test/"), "B", 2).unwrap();
        assert_eq!(b.sidebar_bookmarks().unwrap().len(), 3, "a new bookmark shows without reopening the section");
        assert!(crate::snapshot::snapshot(&b, true).bookmark_bar.is_none());
        b.set_pref(prefs::BOOKMARK_BAR, true);
        b.set_pref(prefs::SIDEBAR_BOOKMARKS, false);
        let bar = crate::snapshot::snapshot(&b, true).bookmark_bar.unwrap();
        assert_eq!(bar.len(), 2);
        assert!(bar.iter().any(|item| item.id == folder && item.url.is_none()));
        b.set_pref(prefs::BOOKMARK_BAR, false);
        assert!(crate::snapshot::snapshot(&b, true).bookmark_bar.is_none());
        assert_eq!(b.sidebar_bookmarks(), None);
    }

    #[test]
    fn a_dragged_bookmark_drops_beside_into_or_above_the_rest() {
        use browser_core::bookmarks::Place;
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let (_, profile) = b.model.profile().unwrap();
        let add = |parent, url, title| b.core.disk.add_bookmark(profile, parent, url, title, 1).unwrap().id;
        let folder = add(None, None, "Work");
        let a = add(None, Some("https://a.test/"), "A");
        let c = add(None, Some("https://c.test/"), "C");
        let titles = |b: &Browser| b.bookmarks().iter().map(|m| (m.title.clone(), m.parent_id)).collect::<Vec<_>>();
        b.drop_bookmark(c, a, Place::Before);
        assert_eq!(titles(&b), [("Work".into(), None), ("C".into(), None), ("A".into(), None)]);
        b.drop_bookmark(a, folder, Place::Into);
        assert_eq!(titles(&b), [("Work".into(), None), ("C".into(), None), ("A".into(), Some(folder))]);
        b.bookmark_to_top(c);
        assert_eq!(titles(&b)[0], ("C".into(), None));
    }

    #[test]
    fn chats_list_only_while_the_profile_has_ai_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let profile = b.current_profile().unwrap();
        let turns = [store::ChatTurn { you: true, text: "hi".into(), by: None, interrupted: false, command: false }];
        b.core.disk.save_chat(profile, None, Some("Trip"), &turns, &[]).unwrap();
        assert_eq!(b.sidebar_chats(), None, "AI is off until the user turns it on");
        b.core.disk.set_profile_ai(profile, true).unwrap();
        assert_eq!(b.sidebar_chats().unwrap()[0].title, "Trip");
        b.set_pref(prefs::SIDEBAR_CHATS, false);
        assert_eq!(b.sidebar_chats(), None);
    }

    #[test]
    fn the_calendar_shows_once_turned_on_and_never_in_a_burner_tab_or_a_private_space() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let profile = b.current_profile().unwrap();
        assert_eq!(b.calendar_profile(), None, "off until the user turns it on");
        b.core.disk.set_calendar(profile, true).unwrap();
        assert_eq!(b.calendar_profile(), Some(profile), "the switch shows it without reopening the window");
        b.open_burner();
        assert_eq!(b.calendar_profile(), None);
        b.leave_burner();
        assert_eq!(b.calendar_profile(), Some(profile));
        b.private_space();
        assert_eq!(b.calendar_profile(), None);
    }

    #[test]
    fn a_tab_that_retitles_itself_in_the_background_is_marked_until_shown() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let first = b.model.active.unwrap();
        b.on_event(first, "finished", &json!({ "url": "https://mail.test/", "title": "Inbox" }));
        b.on_event(first, "title", &json!({ "title": "Inbox" }));
        b.new_tab("https://b.test/");
        b.on_event(first, "title", &json!({ "title": "Inbox (1)" }));
        assert!(b.model.unread(first));
        b.activate(first);
        b.model.seen();
        assert!(!b.model.unread(first));
    }
}
