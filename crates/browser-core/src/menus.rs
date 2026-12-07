// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The items of the sidebar, profile, space, toolbar and Shield menus on every client.

use shield::ShieldLevel;
use store::Id;

use crate::shortcuts::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NewTab,
    ReopenClosed,
    NewFolder,
    NewGroup,
    BookmarkAll,
    ToggleSidebar,
    AutoHideSidebar,
    NewProfile,
    EditProfile(Id),
    CloseAll,
    CloseDuplicates,
    Settings,
    Library,
    NewSpace,
    SwitchSpace(usize),
    RenameSpace,
    EditSpace,
    ShareSpace,
    ShareAllSpaces,
    ImportSpace,
    HideSpace(bool),
    DeleteSpace,
    SidebarToolbar(bool),
    CompactToolbar(bool),
    SiteSettings,
    ToggleMute,
    Shield(ShieldLevel),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Command { command: Command, label: String, enabled: bool, checked: bool, key: Option<Action> },
    Submenu(&'static str, Vec<Item>),
    Separator,
}

impl Item {
    fn new(command: Command, label: impl Into<String>) -> Self {
        Item::Command { command, label: label.into(), enabled: true, checked: false, key: None }
    }

    fn enabled(mut self, on: bool) -> Self {
        if let Item::Command { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    fn checked(mut self, on: bool) -> Self {
        if let Item::Command { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }

    fn key(mut self, action: Action) -> Self {
        if let Item::Command { key, .. } = &mut self {
            *key = Some(action);
        }
        self
    }
}

pub struct Sidebar {
    pub reopenable: bool,
    pub tabs: bool,
    pub sidebar_open: bool,
    pub auto_hide: bool,
    pub profiles: Vec<(Id, String)>,
    pub current_profile: Option<Id>,
    pub unpinned: bool,
    pub duplicates: bool,
}

pub fn sidebar(s: &Sidebar) -> Vec<Item> {
    let profiles = s.profiles.iter().map(|(id, name)| Item::new(Command::EditProfile(*id), name.clone()).checked(s.current_profile == Some(*id))).collect();
    vec![
        Item::new(Command::NewTab, "New Tab").key(Action::NewTab),
        Item::new(Command::ReopenClosed, "Reopen Closed Tab").key(Action::ReopenClosedTab).enabled(s.reopenable),
        Item::Separator,
        Item::new(Command::NewFolder, "New Folder"),
        Item::new(Command::NewGroup, "New Group").key(Action::NewGroup),
        Item::new(Command::BookmarkAll, "Bookmark All Tabs").enabled(s.tabs),
        Item::Separator,
        Item::new(Command::ToggleSidebar, "Show Tabs in Sidebar").key(Action::ToggleSidebar).checked(s.sidebar_open),
        Item::new(Command::AutoHideSidebar, "Auto-Hide Tabs").checked(s.auto_hide),
        Item::Separator,
        Item::new(Command::NewProfile, "New Profile…"),
        Item::Submenu("Edit Profile", profiles),
        Item::Separator,
        Item::new(Command::CloseAll, "Close All Tabs").key(Action::CloseAllTabs).enabled(s.unpinned),
        Item::new(Command::CloseDuplicates, "Close Duplicate Tabs").enabled(s.duplicates),
    ]
}

/// `editable` is `None` for a private space's profile, which cannot be edited.
pub fn profile(editable: Option<Id>) -> Vec<Item> {
    let mut items = vec![
        Item::new(Command::Settings, "Settings…").key(Action::Settings),
        Item::new(Command::Library, "Show Library").key(Action::ToggleLibrary),
        Item::Separator,
    ];
    items.extend(editable.map(|id| Item::new(Command::EditProfile(id), "Edit Profile…")));
    items.extend([Item::new(Command::NewProfile, "New Profile…"), Item::new(Command::NewSpace, "New Space…").key(Action::NewSpace)]);
    items
}

pub struct Space {
    /// The space on screen, whose menu at the sidebar's bottom edge lists the spaces to go to first.
    pub current: bool,
    pub ix: usize,
    pub switchable: Vec<(usize, String)>,
    pub private: bool,
    pub importable: bool,
    pub hidden: bool,
    pub hideable: bool,
    pub deletable: bool,
}

pub fn space(s: &Space) -> Vec<Item> {
    let mut items = Vec::new();
    if s.current {
        items.extend(s.switchable.iter().map(|(ix, name)| Item::new(Command::SwitchSpace(*ix), name.clone()).checked(*ix == s.ix)));
        items.push(Item::Separator);
        items.push(Item::new(Command::RenameSpace, "Rename"));
    }
    items.extend([
        Item::new(Command::EditSpace, "Edit Space…"),
        Item::new(Command::NewSpace, "New Space…").key(Action::NewSpace),
        Item::new(Command::ShareSpace, "Share Space…").enabled(!s.private),
        Item::new(Command::ShareAllSpaces, "Share All Spaces…").enabled(!s.private),
        Item::new(Command::ImportSpace, "Import Space…").enabled(s.importable),
        match s.hidden {
            true => Item::new(Command::HideSpace(false), "Show Space"),
            false => Item::new(Command::HideSpace(true), "Hide Space").enabled(s.hideable),
        },
        Item::Separator,
        Item::new(Command::DeleteSpace, "Delete Space…").enabled(s.deletable),
    ]);
    items
}

pub struct Toolbar {
    pub sidebar: bool,
    pub compact: bool,
    /// The active tab: whether its site has settings, and whether it is muted when it has a site.
    pub active: Option<(bool, Option<bool>)>,
}

pub fn toolbar(t: &Toolbar) -> Vec<Item> {
    let mut items = vec![
        Item::new(Command::SidebarToolbar(!t.sidebar), "Toolbar in Sidebar").checked(t.sidebar),
        Item::Separator,
        Item::new(Command::CompactToolbar(false), "Classic Toolbar").checked(!t.sidebar && !t.compact),
        Item::new(Command::CompactToolbar(true), "Compact Toolbar").checked(!t.sidebar && t.compact),
        Item::Separator,
        Item::new(Command::Settings, "Customize in Settings…").key(Action::Settings),
    ];
    if let Some((site, muted)) = t.active {
        items.push(Item::Separator);
        items.extend(site.then(|| Item::new(Command::SiteSettings, "Site Settings…")));
        items.push(Item::new(Command::ToggleMute, if muted == Some(true) { "Unmute Site" } else { "Mute Site" }).enabled(muted.is_some()));
    }
    items
}

pub fn shield(current: ShieldLevel) -> Vec<Item> {
    ShieldLevel::ALL.into_iter().map(|level| Item::new(Command::Shield(level), level.label()).checked(level == current)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[Item]) -> Vec<&str> {
        items
            .iter()
            .map(|i| match i {
                Item::Command { label, .. } => label.as_str(),
                Item::Submenu(name, _) => name,
                Item::Separator => "-",
            })
            .collect()
    }

    fn find(items: &[Item], wanted: Command) -> Option<&Item> {
        items.iter().find(|i| matches!(i, Item::Command { command, .. } if *command == wanted))
    }

    #[test]
    fn the_sidebar_menu_offers_groups_auto_hide_and_each_profile() {
        let s = Sidebar {
            reopenable: false,
            tabs: true,
            sidebar_open: true,
            auto_hide: false,
            profiles: vec![(1, "Work".into()), (2, "Home".into())],
            current_profile: Some(2),
            unpinned: true,
            duplicates: false,
        };
        let items = sidebar(&s);
        assert_eq!(
            labels(&items),
            [
                "New Tab",
                "Reopen Closed Tab",
                "-",
                "New Folder",
                "New Group",
                "Bookmark All Tabs",
                "-",
                "Show Tabs in Sidebar",
                "Auto-Hide Tabs",
                "-",
                "New Profile…",
                "Edit Profile",
                "-",
                "Close All Tabs",
                "Close Duplicate Tabs"
            ]
        );
        assert!(matches!(find(&items, Command::NewGroup), Some(Item::Command { key: Some(Action::NewGroup), .. })));
        assert!(matches!(find(&items, Command::ReopenClosed), Some(Item::Command { enabled: false, key: Some(Action::ReopenClosedTab), .. })));
        let Some(Item::Submenu(_, profiles)) = items.iter().find(|i| matches!(i, Item::Submenu(..))) else { panic!() };
        assert!(matches!(find(profiles, Command::EditProfile(2)), Some(Item::Command { checked: true, .. })));
        assert!(matches!(find(profiles, Command::EditProfile(1)), Some(Item::Command { checked: false, .. })));
    }

    #[test]
    fn the_profile_menu_names_its_keys_and_edits_only_a_saved_profile() {
        let items = profile(Some(3));
        assert!(matches!(find(&items, Command::Settings), Some(Item::Command { key: Some(Action::Settings), .. })));
        assert!(matches!(find(&items, Command::Library), Some(Item::Command { key: Some(Action::ToggleLibrary), .. })));
        assert!(find(&items, Command::EditProfile(3)).is_some());
        assert!(!profile(None).iter().any(|i| matches!(i, Item::Command { command: Command::EditProfile(_), .. })));
    }

    #[test]
    fn the_space_menu_lists_spaces_only_for_the_current_one() {
        let s = Space {
            current: true,
            ix: 1,
            switchable: vec![(0, "A".into()), (1, "B".into())],
            private: true,
            importable: false,
            hidden: false,
            hideable: false,
            deletable: false,
        };
        let items = space(&s);
        assert_eq!(labels(&items)[..4], ["A", "B", "-", "Rename"]);
        assert!(matches!(find(&items, Command::SwitchSpace(1)), Some(Item::Command { checked: true, .. })));
        assert!(matches!(find(&items, Command::ShareSpace), Some(Item::Command { enabled: false, .. })));
        assert!(matches!(find(&items, Command::ShareAllSpaces), Some(Item::Command { enabled: false, .. })));
        assert!(matches!(find(&items, Command::HideSpace(true)), Some(Item::Command { enabled: false, .. })));
        let other = space(&Space { current: false, hidden: true, ..s });
        assert_eq!(labels(&other)[0], "Edit Space…");
        assert!(find(&other, Command::HideSpace(false)).is_some());
    }

    #[test]
    fn the_toolbar_menu_checks_the_layout_and_adds_the_active_site() {
        let classic = toolbar(&Toolbar { sidebar: false, compact: false, active: None });
        assert!(matches!(find(&classic, Command::CompactToolbar(false)), Some(Item::Command { checked: true, .. })));
        assert!(find(&classic, Command::ToggleMute).is_none());
        let site = toolbar(&Toolbar { sidebar: true, compact: true, active: Some((true, Some(true))) });
        assert!(matches!(find(&site, Command::SidebarToolbar(false)), Some(Item::Command { checked: true, .. })));
        assert!(matches!(find(&site, Command::CompactToolbar(true)), Some(Item::Command { checked: false, .. })));
        assert_eq!(labels(&site)[labels(&site).len() - 2..], ["Site Settings…", "Unmute Site"]);
        let blank = toolbar(&Toolbar { sidebar: false, compact: false, active: Some((false, None)) });
        assert!(matches!(find(&blank, Command::ToggleMute), Some(Item::Command { enabled: false, .. })));
    }

    #[test]
    fn the_shield_menu_checks_the_current_level() {
        let items = shield(ShieldLevel::Strict);
        assert_eq!(labels(&items), ["Standard", "Strict", "Lockdown"]);
        assert!(matches!(find(&items, Command::Shield(ShieldLevel::Strict)), Some(Item::Command { checked: true, .. })));
    }
}
