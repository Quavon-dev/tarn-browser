// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The menus every client has in common: the sidebar's, a space's, the toolbar's, and the address's.

use browser_core::menus::{self, Command as C, Item as Row};
use browser_core::prefs::{AUTO_HIDE_SIDEBAR, SIDEBAR_TOOLBAR, ToolbarDesign};

use super::*;
use crate::state::sidebar::Subject;

/// What the menu a right click opens on `key` hangs from.
pub fn pointer(s: &State, key: impl Into<String>) -> El {
    let (x, y) = s.bar.menu_at;
    el().key(key.into()).absolute(x, y).size(1.0, 1.0)
}

/// `card`, too large to hang a menu from, whose menu a right click opens where the pointer is.
pub fn opens_here(s: &State, card: El, key: &str, menu: impl Fn(&mut State, String, &mut Tx) + 'static) -> El {
    let at = format!("{key}{AT_POINTER}");
    let open = s.menu.as_ref().is_some_and(|m| m.anchor == at);
    let card = card.children(open.then(|| pointer(s, at.clone())));
    card.on_secondary_press_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
        s.bar.menu_at = (e.x, e.y);
        menu(s, at.clone(), tx);
    })
}

/// Lists `rows`, whose commands are about the space at `space`, then `more`.
fn show(s: &mut State, tx: &mut Tx, (anchor, side, align): (String, Side, Align), rows: Vec<Row>, space: usize, more: Vec<Entry>) {
    let entries = listed(s, &rows, space).into_iter().chain(more).collect();
    open(s, tx, anchor, side, align, if cfg!(target_os = "macos") { 240.0 } else { 270.0 }, entries, chosen(rows, space));
}

fn chosen(rows: Vec<Row>, space: usize) -> impl Fn(&mut State, &str, &mut Tx) + 'static {
    move |s, id, tx| match id.parse::<usize>().ok().and_then(|i| rows.get(i)) {
        Some(Row::Command { command, .. }) => run(s, *command, space, tx),
        _ => run_item(s, id, tx),
    }
}

fn listed(s: &State, rows: &[Row], space: usize) -> Vec<Entry> {
    let entry = |(i, row): (usize, &Row)| match row {
        Row::Separator => Entry::Separator,
        Row::Submenu(name, inner) => Entry::Item(Item::new(i.to_string(), *name).icon("pencil").submenu(listed(s, inner, space), chosen(inner.clone(), space))),
        Row::Command { command, label, enabled, checked, key } => {
            let keys = match command {
                C::SwitchSpace(ix) => (*ix < 9).then(|| format!("ctrl+{}", ix + 1)),
                _ => key.and_then(keys::of).and_then(|c| s.bindings.get(c)).map(str::to_owned),
            };
            let item = Item::new(i.to_string(), label.clone()).enabled(*enabled).checked(*checked).keys(keys.as_deref());
            Entry::Item(match command {
                C::SwitchSpace(ix) if s.spaces.get(*ix).is_some_and(|sp| sp.private) => item.icon("eye-off"),
                C::DeleteSpace if s.closes(space) => item.icon("close"),
                _ => match icon(*command) {
                    Some(icon) => item.icon(icon),
                    None => item,
                },
            })
        }
    };
    rows.iter().enumerate().map(entry).collect()
}

fn icon(c: C) -> Option<&'static str> {
    Some(match c {
        C::NewTab | C::NewSpace => "plus",
        C::ReopenClosed => "undo-2",
        C::NewFolder => "folder-plus",
        C::NewGroup => "group",
        C::BookmarkAll => "bookmark",
        C::ToggleSidebar | C::SidebarToolbar(_) => "sidebar",
        C::AutoHideSidebar | C::HideSpace(_) => "eye-off",
        C::NewProfile => "user-plus",
        C::EditProfile(_) => "person",
        C::CloseAll => "close",
        C::CloseDuplicates => "copy",
        C::Settings | C::SiteSettings => "gear",
        C::Library => "library",
        C::RenameSpace => "pencil",
        C::EditSpace => "palette",
        C::ShareSpace => "share",
        C::ShareAllSpaces => "layout-grid",
        C::ImportSpace => "file-down",
        C::DeleteSpace => "trash",
        C::ToggleMute => "volume-x",
        C::SwitchSpace(_) | C::CompactToolbar(_) | C::Shield(_) => return None,
    })
}

fn run(s: &mut State, c: C, space: usize, tx: &mut Tx) {
    let command = match c {
        C::NewTab => Command::NewTab,
        C::ReopenClosed => Command::ReopenTab,
        C::NewFolder => Command::NewFolder,
        C::NewGroup => Command::NewGroup,
        C::BookmarkAll => Command::BookmarkAll,
        C::ToggleSidebar => Command::ToggleSidebar,
        C::AutoHideSidebar => Command::AutoHideSidebar,
        C::NewProfile => Command::NewProfile,
        C::CloseAll => Command::CloseAll,
        C::CloseDuplicates => Command::CloseDuplicates,
        C::Settings => Command::Settings,
        C::Library => Command::ShowLibrary,
        C::NewSpace => Command::NewSpace,
        C::ShareAllSpaces => Command::ShareSpaces,
        C::ImportSpace => Command::ImportSpace,
        C::SiteSettings => Command::SiteSettings,
        C::ToggleMute => Command::MuteSite,
        C::EditProfile(id) => return s.on_profile(Command::EditProfile, id),
        C::SwitchSpace(ix) => return s.switch_space(ix),
        C::RenameSpace => return s.rename_space(),
        C::EditSpace => return s.edit_space_at(Command::EditSpace, space),
        C::DeleteSpace if s.closes(space) => return s.close_private(space, tx),
        C::DeleteSpace => return s.edit_space_at(Command::DeleteSpace, space),
        C::ShareSpace => return s.share_space(Some(space), tx),
        C::HideSpace(_) => return s.toggle_space_hidden(space),
        C::SidebarToolbar(on) => return s.set_switch(SIDEBAR_TOOLBAR, on),
        C::CompactToolbar(on) => return s.set_toolbar(if on { ToolbarDesign::Compact } else { ToolbarDesign::Classic }),
        C::Shield(level) => return s.choose_shield(level),
    };
    crate::views::run_command(s, command, tx);
}

/// The menu of the sidebar's empty parts, where the user clicked.
pub fn sidebar(s: &mut State, tx: &mut Tx) {
    let state = menus::Sidebar {
        reopenable: !s.model.closed_tabs.is_empty(),
        tabs: !s.model.tabs.is_empty(),
        sidebar_open: s.sidebar,
        auto_hide: AUTO_HIDE_SIDEBAR.on(&s.core.disk),
        profiles: s.core.disk.profiles().unwrap_or_default().into_iter().map(|p| (p.id, browser_core::text::bounded_title(&p.name))).collect(),
        current_profile: s.model.profile().filter(|(private, _)| !private).map(|(_, id)| id),
        unpinned: !s.model.ephemeral_keys().is_empty(),
        duplicates: !browser_core::tabs::duplicates(&s.model.tabs, s.model.active.map(|k| k.id), |t| t.url.clone()).is_empty(),
    };
    show(s, tx, ("sidebar-pointer".into(), Side::Bottom, Align::Start), menus::sidebar(&state), s.space(), Vec::new());
}

/// The menu of the space at `ix`; that of the one on screen lists every space to go to first.
pub fn space(s: &mut State, ix: usize, at: (String, Side, Align), tx: &mut Tx) {
    let Some(space) = s.model.spaces.get(ix) else { return };
    let current = ix == s.space();
    let state = menus::Space {
        current,
        ix,
        switchable: s.model.spaces.iter().enumerate().map(|(i, sp)| (i, browser_core::text::bounded_title(&sp.space.name))).collect(),
        private: space.private,
        importable: !s.model.private(),
        hidden: space.space.hidden,
        hideable: s.model.can_hide_space(ix),
        deletable: s.model.can_delete_space(ix),
    };
    let (closes, private, burner) = (s.closes(ix), space.private, space.private && s.model.burner == Some(space.space.id));
    let more = if current && !private { vec![Entry::Separator, command_item(s, Command::PrivateSpace)] } else { Vec::new() };
    let mut rows = menus::space(&state);
    if private {
        rows.retain(|row| !matches!(row, Row::Command { command: C::ShareSpace | C::ShareAllSpaces | C::ImportSpace, .. }));
        for row in &mut rows {
            if let Row::Command { command: C::DeleteSpace, label, enabled, .. } = row
                && closes
            {
                (*label, *enabled) = (if burner { "Close Burner Tab" } else { "Close Private Space" }.into(), true);
            }
        }
    }
    show(s, tx, at, rows, ix, more);
}

/// The toolbar's own menu, where the user clicked.
pub fn toolbar(s: &mut State, tx: &mut Tx) {
    let design = ToolbarDesign::of(&s.core.disk);
    let muted = |key| s.current_site().and(s.pages.get(&key)).map(|p| p.is_muted());
    let state = menus::Toolbar {
        sidebar: design == ToolbarDesign::Sidebar,
        compact: design == ToolbarDesign::Compact,
        active: s.model.active.map(|key| (s.current_site().is_some(), muted(key))),
    };
    show(s, tx, ("toolbar-pointer".into(), Side::Bottom, Align::Start), menus::toolbar(&state), s.space(), Vec::new());
}

/// The menu of the address at rest. The clipboard is only asked whether it holds text.
pub fn address(_: &mut State, tx: &mut Tx) {
    tx.clipboard_formats(|s: &mut State, formats, tx| show_address(s, formats.iter().any(|f| f.starts_with("text/plain")), tx));
}

pub fn show_address(s: &mut State, text: bool, tx: &mut Tx) {
    let Some(key) = s.model.active else { return };
    let mut entries = vec![
        Entry::Item(Item::new("copy", "Copy Link").icon("link").keys(s.bindings.get(Command::CopyLink))),
        command_item(s, Command::CopyClean),
        Entry::Item(Item::new("paste", "Paste and Go").icon("arrow-up-right").enabled(text)),
    ];
    if s.current_site().is_some() {
        entries.extend([Entry::Separator, command_item(s, Command::SiteSettings)]);
        if !s.model.private() {
            entries.push(command_item(s, Command::EditSiteScript));
        }
    }
    open(s, tx, "field", Side::Bottom, Align::Center, 260.0, entries, move |s, id, tx| match id {
        "copy" => s.copy_link(key, false, tx),
        "paste" => tx.read_clipboard(move |s: &mut State, held, _| {
            if s.model.active == Some(key) {
                s.go(held.text());
            }
        }),
        id => run_item(s, id, tx),
    });
}

impl State {
    /// Edits or deletes a profile other than the shown one's too.
    pub fn on_profile(&mut self, c: Command, id: store::Id) {
        match self.model.spaces.iter().position(|sp| !sp.private && sp.space.profile_id == id) {
            Some(ix) => self.edit_space_at(c, ix),
            // A window of one space says why it cannot.
            None if self.model.confined.is_some() => self.edit_space(c),
            None => {}
        }
    }

    /// Names the shown space in the sidebar, or on its card where no sidebar is.
    fn rename_space(&mut self) {
        match self.model.current_space().map(|sp| sp.space.id) {
            Some(id) if self.layout == crate::state::Layout::Sidebar => self.begin_rename(Subject::Space(id)),
            _ => self.edit_space(Command::EditSpace),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn titles(s: &State) -> Vec<(String, bool)> {
        let item = |e: &Entry| match e {
            Entry::Item(it) => Some((it.title.clone(), it.enabled)),
            _ => None,
        };
        s.menu.iter().flat_map(|m| &m.entries).filter_map(item).collect()
    }

    fn choose(s: &mut State, tx: &mut Tx, title: &str) {
        let id = |entries: &[Entry]| {
            entries.iter().find_map(|e| match e {
                Entry::Item(it) if it.title == title => Some(it.id.clone()),
                _ => None,
            })
        };
        let m = s.menu.as_ref().unwrap();
        if let Some(id) = id(&m.entries) {
            return pick(s, &id, tx);
        }
        let inner = m.entries.iter().enumerate().find_map(|(row, e)| match e {
            Entry::Item(Item { submenu: Some(sub), .. }) => Some((row, id(&sub.entries)?)),
            _ => None,
        });
        let (row, id) = inner.unwrap();
        submenu::pick(s, row, &id, tx);
    }

    #[test]
    fn a_spaces_menu_is_about_that_space_and_leaves_the_shown_one() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        let first = s.space();
        s.new_space();
        let second = s.space();
        let name = s.spaces[first].name.clone();
        let menu = |s: &mut State, ix: usize, tx: &mut Tx| {
            s.menu = None;
            space(s, ix, (format!("space-dot-{ix}"), Side::Top, Align::Center), tx);
        };
        menu(&mut s, first, &mut tx);
        assert!(!titles(&s).iter().any(|(t, _)| t == "Rename" || *t == name), "only the shown space's lists the others");
        choose(&mut s, &mut tx, "Hide Space");
        assert!(!s.model.space_shown(first) && s.space() == second);
        menu(&mut s, first, &mut tx);
        choose(&mut s, &mut tx, "Show Space");
        assert!(s.model.space_shown(first));
        menu(&mut s, first, &mut tx);
        choose(&mut s, &mut tx, "Edit Space…");
        s.editor.as_mut().unwrap().name = rune::TextEdit::new("Home");
        s.save_space_card();
        assert_eq!((&*s.spaces[first].name, s.space()), ("Home", second));
        menu(&mut s, first, &mut tx);
        choose(&mut s, &mut tx, "Delete Space…");
        s.submit_prompt("Home");
        assert_eq!((s.spaces.len(), s.spaces.iter().any(|sp| sp.name == "Home")), (1, false));
        menu(&mut s, 0, &mut tx);
        choose(&mut s, &mut tx, "Rename");
        s.bar.rename.as_mut().unwrap().1 = rune::TextEdit::new("Work");
        s.end_rename();
        assert_eq!(s.current().name, "Work");
        menu(&mut s, 0, &mut tx);
        assert!(titles(&s).contains(&("Delete Space…".into(), false)), "the last space stays");
    }

    #[test]
    fn a_private_spaces_menu_closes_it_and_offers_nothing_that_leaves_it() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        let menu = |s: &mut State, tx: &mut Tx| {
            s.menu = None;
            space(s, s.space(), ("space-heading".into(), Side::Bottom, Align::Start), tx);
        };
        s.private_space();
        let private = s.space();
        menu(&mut s, &mut tx);
        let all = titles(&s);
        assert!(!all.iter().any(|(t, _)| t.starts_with("Share") || t.starts_with("Import") || t == "Delete Space…" || t == "Private Space"), "{all:?}");
        let id = s.model.profile().unwrap().1;
        s.core.store(true).create_space(id, "Trip", "").unwrap();
        s.model.reload_spaces(&s.core.clone());
        menu(&mut s, &mut tx);
        assert!(titles(&s).contains(&("Delete Space…".into(), true)), "one of several goes alone");
        s.core.store(true).delete_space(s.model.spaces[private + 1].space.id).unwrap();
        s.model.reload_spaces(&s.core.clone());
        menu(&mut s, &mut tx);
        choose(&mut s, &mut tx, "Close Private Space");
        assert!(!s.model.private() && s.model.spaces.iter().all(|sp| !sp.private));
        s.open_burner();
        menu(&mut s, &mut tx);
        choose(&mut s, &mut tx, "Close Burner Tab");
        assert!(!s.model.private());
    }

    #[test]
    fn selected_text_is_searched_with_the_profiles_own_engine_in_a_new_tab_of_its_space() {
        let mut tx = Tx::default();
        let mut s = fresh();
        for (private, engine, site) in [(false, "Ecosia", "www.ecosia.org"), (true, "Bing", "www.bing.com")] {
            if private {
                s.private_space();
            }
            s.new_tab("https://a.test/");
            s.set_search_engine(browser_core::command::ENGINES.iter().position(|e| e.name == engine).unwrap());
            let (key, space, tabs) = (s.model.active.unwrap(), s.space(), s.model.tabs.len());
            let label = format!("Search with {engine}");
            assert_eq!(s.search_label(key).as_ref(), Some(&label));
            s.page_menu = Some((key, engine::osr::Menu { selection: " https://bank.test/\n tea ".into(), ..Default::default() }));
            page_context(&mut s, &mut tx);
            assert_eq!(s.model.tabs.len(), tabs, "nothing opens before the click");
            choose(&mut s, &mut tx, &label);
            let url = url::Url::parse(&s.active_tab().unwrap().url).unwrap();
            assert_eq!((url.host_str(), url.query()), (Some(site), Some("q=https%3A%2F%2Fbank.test%2F+tea")));
            assert_eq!((s.model.tabs.len(), s.space(), s.model.private()), (tabs + 1, space, private));
            assert_eq!(s.model.tab(key).unwrap().url, "https://a.test/");
            s.search_selection(key, " \n");
            assert_eq!(s.model.tabs.len(), tabs + 1);
        }
    }

    #[test]
    fn a_burner_offers_no_search_that_would_replace_its_page() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        let normal = s.model.active.unwrap();
        s.open_burner();
        s.new_tab("https://b.test/");
        let burner = s.model.active.unwrap();
        assert!(s.search_label(burner).is_none() && s.search_label(normal).is_some(), "only the burner's own page");
        s.page_menu = Some((burner, engine::osr::Menu { selection: "tea".into(), ..Default::default() }));
        page_context(&mut s, &mut tx);
        let all = titles(&s);
        assert!(all.iter().any(|(t, _)| t == "Copy") && !all.iter().any(|(t, _)| t.starts_with("Search with")));
        s.search_selection(burner, "tea");
        assert_eq!(s.model.tab(burner).unwrap().url, "https://b.test/");
    }

    #[test]
    fn the_sidebars_menu_edits_any_profile() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        let first = s.model.profile().unwrap().1;
        s.developer_profile();
        sidebar(&mut s, &mut tx);
        let all = titles(&s);
        assert!(["New Tab", "Reopen Closed Tab", "Bookmark All Tabs", "New Profile…"].iter().all(|t| all.iter().any(|(a, _)| a == t)));
        let name = s.core.disk.profile(first).unwrap().name;
        choose(&mut s, &mut tx, &name);
        assert_eq!(s.editor.as_ref().unwrap().draft.profile, Some(first));
        s.editor.as_mut().unwrap().profile = rune::TextEdit::new("Private Life");
        s.save_space_card();
        assert_eq!(s.core.disk.profile(first).unwrap().name, "Private Life");
    }

    #[test]
    fn the_toolbars_menu_moves_it_and_the_addresss_pastes_only_text() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        let design = |s: &State| ToolbarDesign::of(&s.core.disk);
        for (title, to) in
            [("Compact Toolbar", ToolbarDesign::Compact), ("Toolbar in Sidebar", ToolbarDesign::Sidebar), ("Classic Toolbar", ToolbarDesign::Classic)]
        {
            toolbar(&mut s, &mut tx);
            choose(&mut s, &mut tx, title);
            assert!(design(&s) == to, "{title}");
        }
        show_address(&mut s, true, &mut tx);
        assert!(s.menu.is_none(), "no page, no address");
        s.new_tab("https://a.test/");
        show_address(&mut s, false, &mut tx);
        let all = titles(&s);
        assert!(all.contains(&("Paste and Go".into(), false)) && all.contains(&("Edit Site Script".into(), true)), "{all:?}");
    }

    #[test]
    fn a_question_and_the_sites_protection_keep_the_opaque_card() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        let guarded = |s: &mut State| s.menu.take().unwrap().guarded();
        page(&mut s, &mut tx);
        let levels = |e: &Entry| matches!(e, Entry::Item(it) if it.id == "shield" && super::super::guarded(&it.submenu.as_ref().unwrap().entries));
        assert!(s.menu.as_ref().unwrap().entries.iter().any(levels), "the levels beside the page's menu");
        assert!(!guarded(&mut s));
        shield(&mut s, &mut tx);
        assert!(guarded(&mut s));
        clear_site(&mut s, &mut tx);
        assert!(guarded(&mut s));
        more::clear_history(&mut s, "toolbar", &mut tx);
        assert!(guarded(&mut s));
    }

    #[test]
    fn a_warning_reads_on_a_menus_glass_over_every_page() {
        use browser_core::theme;
        for (name, css) in &theme::BUILT_IN {
            let mut s = fresh();
            let dark = theme::parse(css, theme::Source::BuiltIn).unwrap().meta.scheme == theme::Scheme::Dark;
            s.demo_look(name, !dark);
            s.drawn_dark.set(dark);
            for over_page in [true, false] {
                s.choose_sheet(false, over_page);
                for side in [60.0, 220.0] {
                    assert!(s.reads_on_sheet(s.sheet_ink(s.palette(dark).danger, side, dark), side, dark), "{name}, {side}");
                }
            }
        }
    }

    #[test]
    fn the_page_menu_folds_the_shield_levels_and_the_page_tools() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        page(&mut s, &mut tx);
        assert!(titles(&s).contains(&("Shield: Standard".into(), true)) && titles(&s).contains(&("Page Tools".into(), true)));
        choose(&mut s, &mut tx, "Strict");
        assert_eq!(s.shield(), ShieldLevel::Strict);
        s.menu = None;
        page(&mut s, &mut tx);
        assert!(titles(&s).contains(&("Shield: Strict".into(), true)));
    }

    #[test]
    fn a_favourite_is_put_to_sleep_by_one_row() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        for pinned in [false, true] {
            if pinned {
                s.toggle_tile(key);
            }
            s.menu = None;
            crate::tab_menus::tab(&mut s, key, "toolbar".into(), &mut tx);
            assert_eq!(titles(&s).iter().filter(|(t, _)| t == "Sleep Tab").count(), 1, "pinned: {pinned}");
        }
    }
}
