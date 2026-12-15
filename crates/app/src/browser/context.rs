// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use engine::menu::Item;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{ClipboardItem, Context, Pixels, Point, PromptLevel, Window, px};
use store::{Counter, Id, SavedWindow, Tab, WebEngine};
use url::Url;

use browser_core::closed::{Closed, ClosedGroup, ClosedTab};
use browser_core::live_folder;
use browser_core::menus;
use browser_core::tab_menu;
use browser_core::undo::Step;

use super::{Browser, TabKey, now};
use crate::groups::RenameTarget;
use crate::prefs::Pref;
use crate::settings::SettingsPane;

pub(crate) fn bar_label(mark: &store::Bookmark) -> String {
    let title = match mark.url.as_deref() {
        Some(url) => browser_core::bookmarks::title_or_host(&mark.title, url),
        None if mark.title.trim().is_empty() => browser_core::bookmarks::NEW_FOLDER.to_owned(),
        None => browser_core::text::bounded_title(&mark.title),
    };
    let title = title.replace(['\t', '\r', '\n', '\0'], " ");
    if title.chars().count() > 64 { format!("{}…", title.chars().take(63).collect::<String>()) } else { title }
}

// Keep large imports within the native menu's resource limits. The library
// always offers the complete folder, including entries beyond the menu budget.
fn bookmark_dropdown(
    children: &std::collections::HashMap<Id, Vec<&store::Bookmark>>,
    profile: (bool, Id),
    id: Id,
    depth: usize,
    remaining: &mut usize,
) -> Vec<Item<Cmd>> {
    let mut items = Vec::new();
    let mut promote = Vec::new();
    let mut truncated = false;
    for mark in children.get(&id).into_iter().flatten() {
        if *remaining == 0 || depth >= 10 {
            truncated = true;
            break;
        }
        *remaining -= 1;
        let label = bar_label(mark);
        if mark.url.is_some() {
            items.push(Item::action(label.clone(), Cmd::Bar(profile, mark.id, BarAction::Open)));
        } else {
            items.push(Item::Submenu(label.clone(), bookmark_dropdown(children, profile, mark.id, depth + 1, remaining)));
        }
        promote.push(Item::action(label, Cmd::Bar(profile, mark.id, BarAction::Promote)));
    }
    let cmd = |action| Cmd::Bar(profile, id, action);
    if !promote.is_empty() {
        items.push(Item::Separator);
        items.push(Item::Submenu("Move to Bookmarks Bar".into(), promote));
    }
    if depth > 0 {
        items.push(Item::action("Move This Folder to Bookmarks Bar", cmd(BarAction::Promote)));
    }
    items.push(Item::action("New Folder…", cmd(BarAction::NewFolder)));
    items.push(Item::action(if truncated { "Show All in Library…" } else { "Manage Folder…" }, cmd(BarAction::Manage)));
    items
}

#[derive(Clone, Copy)]
pub enum BarAction {
    Html,
    Tabs,
    Window,
    Private,
    Group,
    Clipboard(bool),
    Paste,
    Delete,
    Add(bool),
    Hide,
    Open,
    Edit,
    Manage,
    Promote,
    Step(bool),
    File(Id),
    NewFolder,
}

#[derive(Clone)]
pub enum Cmd {
    GoToHistory(TabKey, i32, url::Url),
    Open(TabKey),
    Reload(TabKey),
    Duplicate(TabKey),
    CopyLink(TabKey, bool),
    TogglePin(TabKey),
    ToggleTile(TabKey),
    MoveToSpace(TabKey, usize),
    Close(TabKey),
    CloseOthers(TabKey),
    CloseBelow(TabKey),
    CloseDuplicates,
    NewTab,
    ReopenClosed,
    NewFolder(Option<Id>),
    ToggleSidebar,
    AutoHideSidebar,
    CloseAll,
    DeleteFolder(Id),
    MakeLive(Id),
    OpenLiveSource(Id),
    StopLive(Id),
    NewSpace,
    DeleteSpace(usize),
    HideSpace(usize, bool),
    CompactToolbar(bool),
    SidebarToolbar(bool),
    Library,
    SwitchSpace(usize),
    SidebarChats(bool),
    SidebarBookmarks(bool),
    ManageBookmarks,
    Bar((bool, Id), Id, BarAction),
    Settings,
    Rename(RenameTarget),
    ChangeIcon(RenameTarget),
    EditSpace(usize),
    ShareSpace(usize),
    ShareAllSpaces,
    ImportSpace,
    NewGroup(Option<TabKey>),
    SetGroup(TabKey, Option<Id>),
    NewTabInGroup(Id),
    Ungroup(Id),
    CloseGroup(Id),
    Group(crate::groups::GroupCmd),
    Bookmark(TabKey),
    BookmarkAll,
    NewProfile,
    EditProfile(Id),
    ToggleMute(TabKey),
    ResetTitle(TabKey),
    ReturnToPinned(TabKey),
    SetPinnedUrl(TabKey),
    Sleep(Vec<TabKey>),
    SiteSettings,
    EditSiteScript,
    PasteAndGo,
    Split(TabKey),
    LeaveSplit(TabKey),
    RotateSplit(TabKey),
    CloseSplit(TabKey),
    SwitchWebEngine(TabKey, WebEngine),
    ProfileShield(shield::ShieldLevel),
    Organize(browser_core::sidebar::Organize),
    QuickLink(browser_core::quick_links::MenuCommand, usize),
}

impl Browser {
    pub fn tab_menu(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_hover_card(cx);
        let Some(tab) = self.model.tab(key) else { return };
        let active = self.model.active == Some(key);
        let rest = self.model.other_tabs(key);
        let state = tab_menu::Tab {
            kind: tab.kind,
            foreign: self.model.foreign(key),
            active,
            has_link: self.tab_url(key).is_some(),
            engine: (cfg!(feature = "chromium") && !key.private).then(|| (self.tab_web_engine(key), self.web_engine_switch(key).is_some())),
            split: self.splits.menu(self.model.active, key),
            split_view: true,
            burner: self.model.burner_shown(),
            custom_title: !tab.custom_title.is_empty(),
            drift: self.return_url(key).and_then(|u| u.host_str().map(ui::text::bounded_title)),
            drifted: self.tab_url(key).and_then(|url| self.model.pinned_drift(key, &url)).is_some(),
            grouped: tab.group_id.is_some(),
            muted: self.tab_url(key).and_then(|u| super::tab_host(&u)).map(|_| self.tab_muted(key)),
            sleepable: !active && !self.sleeping(key) && !self.in_split(key),
            sleep_others: rest.iter().any(|k| !self.sleeping(*k) && self.model.active != Some(*k) && !self.in_split(*k)),
            others: self.model.ephemeral_keys().iter().any(|k| *k != key),
            below: !browser_core::sidebar::tabs_below(&self.model, key).is_empty(),
            spaces: self.model.move_targets(&self.core, key).into_iter().map(|ix| (ix, ui::text::bounded_title(&self.model.spaces[ix].space.name))).collect(),
            groups: self.model.groups.iter().filter(|g| Some(g.id) != tab.group_id).map(|g| (g.id, ui::text::bounded_title(&g.name))).collect(),
        };
        let items = self.tab_menu_items(key, tab_menu::items(&state, |_| true), &rest, cx);
        self.show_menu(items, window, cx);
    }

    fn tab_menu_items(&self, key: TabKey, items: Vec<tab_menu::Item>, rest: &[TabKey], cx: &gpui::App) -> Vec<Item<Cmd>> {
        use tab_menu::Command as C;
        items
            .into_iter()
            .map(|item| match item {
                tab_menu::Item::Separator => Item::Separator,
                tab_menu::Item::Submenu(name, inner) => Item::Submenu(name.into(), self.tab_menu_items(key, inner, rest, cx)),
                tab_menu::Item::Command(command, label, enabled, shortcut) => {
                    let cmd = match command {
                        C::Reload => Cmd::Reload(key),
                        C::Open => Cmd::Open(key),
                        C::Duplicate => Cmd::Duplicate(key),
                        C::SwitchEngine => Cmd::SwitchWebEngine(key, self.web_engine_switch(key).unwrap_or(WebEngine::Chromium)),
                        C::CopyLink => Cmd::CopyLink(key, false),
                        C::CopyCleanLink => Cmd::CopyLink(key, true),
                        C::Bookmark => Cmd::Bookmark(key),
                        C::Split => Cmd::Split(key),
                        C::LeaveSplit => Cmd::LeaveSplit(key),
                        C::RotateSplit => Cmd::RotateSplit(key),
                        C::CloseSplit => Cmd::CloseSplit(key),
                        C::TogglePin => Cmd::TogglePin(key),
                        C::ToggleTile => Cmd::ToggleTile(key),
                        C::Rename => Cmd::Rename(RenameTarget::Tab(key.id)),
                        C::ResetTitle => Cmd::ResetTitle(key),
                        C::ReturnToPinned => Cmd::ReturnToPinned(key),
                        C::SetPinnedUrl => Cmd::SetPinnedUrl(key),
                        C::MoveToSpace(ix) => Cmd::MoveToSpace(key, ix),
                        C::AddToGroup(id) => Cmd::SetGroup(key, Some(id)),
                        C::NewGroup => Cmd::NewGroup(Some(key)),
                        C::RemoveFromGroup => Cmd::SetGroup(key, None),
                        C::ToggleMute => Cmd::ToggleMute(key),
                        C::Sleep => Cmd::Sleep(vec![key]),
                        C::SleepOthers => Cmd::Sleep(rest.to_vec()),
                        C::Unload | C::Close => Cmd::Close(key),
                        C::CloseOthers => Cmd::CloseOthers(key),
                        C::CloseBelow => Cmd::CloseBelow(key),
                    };
                    let dot = match command {
                        C::AddToGroup(id) => self.model.groups.iter().find(|g| g.id == id).map(|g| engine::menu::Image::Dot(crate::sidebar::group_rgb(g))),
                        _ => None,
                    };
                    let keys = shortcut.and_then(crate::shortcuts::gpui_action).map_or(String::new(), |a| crate::shortcuts::keys(a, cx));
                    let item = Item::action(label, cmd).enabled(enabled).key(keys);
                    if dot.is_some() { item.image(dot) } else { item }
                }
            })
            .collect()
    }

    pub fn folder_menu(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = vec![
            Item::action("Rename", Cmd::Rename(RenameTarget::Folder(id))),
            Item::action("Change Icon…", Cmd::ChangeIcon(RenameTarget::Folder(id))),
            Item::action("New Subfolder", Cmd::NewFolder(Some(id))),
            Item::Separator,
        ];
        if live_folder::source_of(&self.model, id).is_some() {
            items.extend([Item::action(live_folder::OPEN_SOURCE, Cmd::OpenLiveSource(id)), Item::action(live_folder::STOP, Cmd::StopLive(id))]);
        } else if live_folder::offered(&self.model) {
            items.push(Item::action(live_folder::MAKE_LIVE, Cmd::MakeLive(id)));
        }
        items.extend([Item::Separator, Item::action("Delete Folder…", Cmd::DeleteFolder(id))]);
        self.show_menu(items, window, cx);
    }

    pub fn group_menu(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![
            Item::action("Rename", Cmd::Rename(RenameTarget::Group(id))),
            Item::action("Change Icon…", Cmd::ChangeIcon(RenameTarget::Group(id))),
            Item::action("New Tab in Group", Cmd::NewTabInGroup(id)),
            self.group_color_menu(id, Cmd::Group),
            Item::Separator,
            Item::action("Ungroup", Cmd::Ungroup(id)),
            Item::Separator,
            Item::action("Close Group", Cmd::CloseGroup(id)),
        ];
        self.show_menu(items, window, cx);
    }

    pub fn sidebar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.core.disk.profiles().unwrap_or_default();
        let state = menus::Sidebar {
            reopenable: !self.model.closed_tabs.is_empty(),
            tabs: !self.model.tabs.is_empty(),
            sidebar_open: self.sidebar_open,
            auto_hide: self.pref(Pref::AutoHideSidebar),
            profiles: all.iter().map(|p| (p.id, ui::text::bounded_title(&p.name))).collect(),
            current_profile: self.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id),
            unpinned: !self.model.ephemeral_keys().is_empty(),
            duplicates: !self.duplicate_tabs().is_empty(),
        };
        let active = self.model.active;
        let dot = |command| match command {
            menus::Command::EditProfile(id) => all
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| ui::theme::PROFILE_COLORS.iter().find(|(name, _)| *name == p.color))
                .map(|(_, rgb)| engine::menu::Image::Dot(*rgb)),
            _ => None,
        };
        let items = self.menu_items(menus::sidebar(&state), &|c| self.menu_cmd(c, active, self.model.space_ix), &dot, cx);
        self.show_menu(items, window, cx);
    }

    pub fn organize_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use browser_core::sidebar::{Organize, cleanable, organize};
        let assistant = self.assistant_origin().is_some_and(|(o, on)| on && browser_core::assistant::allowed(o));
        let tidy = browser_core::sidebar::tidy_offered(&self.model, &self.core);
        let items = organize(cleanable(&self.model), assistant, tidy)
            .into_iter()
            .map(|(label, o)| {
                let item = Item::action(label, Cmd::Organize(o));
                if o == Organize::NewGroup { item.key(crate::shortcuts::keys(&crate::NewGroup, cx)) } else { item }
            })
            .collect();
        self.show_menu(items, window, cx);
    }

    pub fn space_menu(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let current = ix == self.model.space_ix;
        let space = &self.model.spaces[ix];
        let state = menus::Space {
            current,
            ix,
            switchable: (0..self.model.spaces.len())
                .filter(|i| current && self.model.space_shown(*i))
                .map(|i| (i, ui::text::bounded_title(&self.model.spaces[i].space.name)))
                .collect(),
            private: space.private,
            importable: !self.model.private(),
            hidden: space.space.hidden,
            hideable: self.model.can_hide_space(ix),
            deletable: self.model.can_delete_space(ix),
        };
        let items = self.menu_items(menus::space(&state), &|c| self.menu_cmd(c, None, ix), &|_| None, cx);
        self.show_menu(items, window, cx);
    }

    pub fn chats_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![
            Item::action("Hide Chats in Sidebar", Cmd::SidebarChats(false)),
            Item::Separator,
            Item::action("Customize in Settings…", Cmd::Settings).key(crate::shortcuts::keys(&crate::Settings, cx)),
        ];
        self.show_menu(items, window, cx);
    }

    /// Windows uses a custom popup over the native page for mouse interaction.
    pub(crate) fn bar_menu(&mut self, id: Id, contents: bool, window: &mut Window, cx: &mut Context<Self>) {
        use browser_core::bookmarks::{move_targets, step};
        let Some(profile) = self.model.profile() else { return };
        let mark = self.bookmarks.iter().find(|m| m.id == id);
        if id != 0 && mark.is_none() {
            return;
        }
        let command = |action| Cmd::Bar(profile, id, action);
        let items = if contents && mark.is_some_and(|m| m.url.is_none()) {
            let mut children = std::collections::HashMap::new();
            for m in &self.bookmarks {
                if let Some(parent) = m.parent_id {
                    children.entry(parent).or_insert_with(Vec::new).push(m);
                }
            }
            let mut remaining = 500;
            bookmark_dropdown(&children, profile, id, 0, &mut remaining)
        } else {
            use BarAction as A;
            let mut items = vec![];
            let dest = mark.and_then(|m| if m.url.is_none() { Some(id) } else { m.parent_id });
            if let Some(m) = mark {
                let folder = m.url.is_none();
                let count = if folder { self.bookmarks.iter().filter(|m| m.parent_id == Some(id) && m.url.is_some()).count() } else { 1 };
                let open = if folder { format!("Abrir tudo ({count})") } else { "Abrir".to_owned() };
                items.push(Item::action(if folder { open.clone() } else { "Abrir em nova guia".into() }, command(A::Tabs)).enabled(count > 0));
                items.push(Item::action(format!("{open} em uma nova janela"), command(A::Window)).enabled(count > 0));
                items.push(Item::action(format!("{open} em uma janela anônima"), command(A::Private)).enabled(count > 0));
                items.push(Item::action(format!("{open} em um novo grupo de guias"), command(A::Group)).enabled(count > 0 && !self.model.burner_shown()));
                items.push(Item::Separator);
                items.push(Item::action(if folder { "Renomear…" } else { "Editar…" }, command(A::Edit)));
                items.push(Item::Separator);
                items.push(Item::action("Recortar", command(A::Clipboard(true))));
                items.push(Item::action("Copiar", command(A::Clipboard(false))));
            }
            let paste = self.bar.clipboard.is_some_and(|(p, source, _)| {
                p == profile
                    && self.bookmarks.iter().any(|m| m.id == source)
                    && !dest.is_some_and(|d| browser_core::bookmarks::subtree(&self.bookmarks, source).contains(&d))
            });
            items.push(Item::action("Colar", command(A::Paste)).enabled(paste));
            if let Some(m) = mark {
                items.push(Item::Separator);
                items.push(Item::action("Excluir", command(A::Delete)));
                let mut moves = vec![];
                if m.parent_id.is_some() {
                    moves.push(Item::action("Barra de favoritos", command(A::Promote)));
                }
                for left in [true, false] {
                    let label = match (m.parent_id.is_some(), left) {
                        (true, true) => "Para cima",
                        (true, false) => "Para baixo",
                        (false, true) => "Para a esquerda",
                        _ => "Para a direita",
                    };
                    moves.push(Item::action(label, command(A::Step(left))).enabled(step(&self.bookmarks, id, left).is_some()));
                }
                moves.extend(move_targets(&self.bookmarks, id).into_iter().take(200).map(|f| Item::action(bar_label(f), command(A::File(f.id)))));
                items.push(Item::Submenu("Mover".into(), moves));
            }
            items.push(Item::Separator);
            items.push(Item::action("Adicionar página…", command(A::Add(false))));
            items.push(Item::action("Adicionar pasta…", command(A::Add(true))));
            items.push(Item::Separator);
            items.push(Item::action("Importar favoritos de HTML…", command(A::Html)).enabled(!profile.0));
            items.push(Item::action("Abrir o gerenciador de favoritos", Cmd::ManageBookmarks));
            items.push(Item::action("Mostrar barra de favoritos", command(A::Hide)).checked(true));
            items
        };
        if cfg!(windows) && !contents {
            self.bar_context(items, window, cx);
        } else {
            self.show_menu(items, window, cx);
        }
    }

    pub fn bookmarks_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![
            Item::action("Manage Bookmarks", Cmd::ManageBookmarks),
            Item::action("Hide Bookmarks in Sidebar", Cmd::SidebarBookmarks(false)),
            Item::Separator,
            Item::action("Customize in Settings…", Cmd::Settings).key(crate::shortcuts::keys(&crate::Settings, cx)),
        ];
        self.show_menu(items, window, cx);
    }

    /// `id` is `None` for a private space's profile, which cannot be edited.
    pub fn profile_menu(&mut self, id: Option<Id>, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.menu_items(menus::profile(id), &|c| self.menu_cmd(c, None, self.model.space_ix), &|_| None, cx);
        self.show_menu(items, window, cx);
    }

    pub fn shield_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_loaded().map(|rt| rt.profile.shield_level).unwrap_or_default();
        let items = self.menu_items(menus::shield(current), &|c| self.menu_cmd(c, None, self.model.space_ix), &|_| None, cx);
        self.show_menu(items, window, cx);
    }

    pub fn toolbar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.model.active;
        let state = menus::Toolbar {
            sidebar: self.pref(Pref::SidebarToolbar),
            compact: self.pref(Pref::CompactToolbar),
            active: active.map(|key| (self.site().is_some(), self.tab_url(key).and_then(|u| super::tab_host(&u)).map(|_| self.tab_muted(key)))),
        };
        let items = self.menu_items(menus::toolbar(&state), &|c| self.menu_cmd(c, active, self.model.space_ix), &|_| None, cx);
        self.show_menu(items, window, cx);
    }

    fn menu_items(
        &self,
        items: Vec<menus::Item>,
        cmd: &dyn Fn(menus::Command) -> Cmd,
        image: &dyn Fn(menus::Command) -> Option<engine::menu::Image>,
        cx: &gpui::App,
    ) -> Vec<Item<Cmd>> {
        items
            .into_iter()
            .map(|item| match item {
                menus::Item::Separator => Item::Separator,
                menus::Item::Submenu(name, inner) => Item::Submenu(name.into(), self.menu_items(inner, cmd, image, cx)),
                menus::Item::Command { command, label, enabled, checked, key } => {
                    let keys = key.and_then(crate::shortcuts::gpui_action).map_or(String::new(), |a| crate::shortcuts::keys(a, cx));
                    Item::action(label, cmd(command)).key(keys).enabled(enabled).checked(checked).image(image(command))
                }
            })
            .collect()
    }

    /// The command of a menu item, for the active tab and the space at `space`.
    fn menu_cmd(&self, command: menus::Command, active: Option<TabKey>, space: usize) -> Cmd {
        use menus::Command as C;
        match command {
            C::NewTab => Cmd::NewTab,
            C::ReopenClosed => Cmd::ReopenClosed,
            C::NewFolder => Cmd::NewFolder(None),
            C::NewGroup => Cmd::NewGroup(active),
            C::BookmarkAll => Cmd::BookmarkAll,
            C::ToggleSidebar => Cmd::ToggleSidebar,
            C::AutoHideSidebar => Cmd::AutoHideSidebar,
            C::NewProfile => Cmd::NewProfile,
            C::EditProfile(id) => Cmd::EditProfile(id),
            C::CloseAll => Cmd::CloseAll,
            C::CloseDuplicates => Cmd::CloseDuplicates,
            C::Settings => Cmd::Settings,
            C::Library => Cmd::Library,
            C::NewSpace => Cmd::NewSpace,
            C::SwitchSpace(ix) => Cmd::SwitchSpace(ix),
            C::ImportSpace => Cmd::ImportSpace,
            C::SidebarToolbar(on) => Cmd::SidebarToolbar(on),
            C::CompactToolbar(on) => Cmd::CompactToolbar(on),
            C::SiteSettings => Cmd::SiteSettings,
            C::Shield(level) => Cmd::ProfileShield(level),
            C::ToggleMute => active.map_or(Cmd::Settings, Cmd::ToggleMute),
            C::RenameSpace => Cmd::Rename(RenameTarget::Space(self.model.spaces[space].space.id)),
            C::EditSpace => Cmd::EditSpace(space),
            C::ShareSpace => Cmd::ShareSpace(space),
            C::ShareAllSpaces => Cmd::ShareAllSpaces,
            C::HideSpace(hidden) => Cmd::HideSpace(space, hidden),
            C::DeleteSpace => Cmd::DeleteSpace(space),
        }
    }

    /// The address at rest: copy it, or go to the address or search on the clipboard.
    pub fn address_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text()).is_some_and(|t| !t.trim().is_empty());
        let mut items = vec![
            Item::action("Copy Link", Cmd::CopyLink(key, false)).key(crate::shortcuts::keys(&crate::CopyLink, cx)),
            Item::action("Copy Clean Link", Cmd::CopyLink(key, true)).key(crate::shortcuts::keys(&crate::CopyCleanLink, cx)),
            Item::action("Paste and Go", Cmd::PasteAndGo).enabled(clipboard),
        ];
        if self.site().is_some() {
            items.extend([Item::Separator, Item::action("Site Settings…", Cmd::SiteSettings)]);
            if !self.model.private() {
                items.push(Item::action("Edit Site Script…", Cmd::EditSiteScript));
            }
        }
        self.show_menu(items, window, cx);
    }

    /// The menu runs AppKit's modal tracking loop, so it opens from a task, outside this update.
    /// Commands run in the main window, also when the menu opened over the floating sidebar.
    /// A start card pill's `tab_stop` blurs on press; while the command field is typing, give it the
    /// keyboard back so typing continues after the menu.
    pub(crate) fn keep_command_focus(&mut self, typing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if typing {
            window.focus(&gpui::Focusable::focus_handle(self.command.read(cx), cx));
        }
    }

    pub(crate) fn show_menu(&mut self, items: Vec<Item<Cmd>>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        // A button in the window's lower half, such as the sidebar's bottom edge, opens its menu upwards.
        let anchor = self.menu_at.take().filter(|b| b.size.width > px(0.));
        let above = anchor.is_some_and(|b| b.center().y > window.viewport_size().height / 2.);
        let at = anchor.and_then(|b| if above { Some((f32::from(b.origin.x).into(), f32::from(b.top()).into())) } else { below(b) });
        let main = self.peek.main.filter(|_| self.peek.is_window(window));
        // The anchor is in the floating sidebar's own window, which sits below the toolbar.
        let Some(host) = (if main.is_some() { engine::Host::from_window(window) } else { self.host.clone() }) else { return };
        self.menu_open += 1;
        cx.spawn_in(window, async move |this, cx| {
            let cmd = ui::menu::show(&host, crate::menu_glyphs::with_glyphs(items), at, above, cx).await;
            this.update(cx, |b, _| b.menu_open = b.menu_open.saturating_sub(1)).ok();
            if let Some(cmd) = cmd {
                match main {
                    Some(main) => main.update(cx, |b, window, cx| b.run(cmd, window, cx)).ok(),
                    None => this.update_in(cx, |b, window, cx| b.run(cmd, window, cx)).ok(),
                };
            }
        })
        .detach();
    }

    /// The Edit menu on the page when no field of the shell has the keyboard; on macOS the
    /// menu's own commands reach the page through the responder chain.
    #[cfg(windows)]
    pub(crate) fn edit_page(&mut self, command: engine::chromium::EditCommand, window: &Window) {
        if let Some(view) = self.active_view().filter(|_| self.focus.is_focused(window)) {
            view.edit(command);
        }
    }

    /// Windows has no menu bar, so the toolbar's menu button shows the app's menus as one native
    /// menu and runs the chosen command in this window.
    pub(crate) fn open_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(host) = self.host.clone() else { return };
        // This window's menus, not the app-wide ones another window may have set last.
        let (menus, mut marks) = crate::menus(self.dynamic_menus());
        let idle = |a: &dyn gpui::Action| self.idle(a);
        let items = menus
            .into_iter()
            .map(|m| {
                let marked: Vec<Marked> = marks
                    .iter_mut()
                    .find(|(name, _)| m.name == *name)
                    .map(|(_, marks)| marks.drain(..).map(|k| (k.title, k.checked, k.image)).collect())
                    .unwrap_or_default();
                app_menu(m.owned(), &mut marked.into_iter().peekable(), &idle, cx)
            })
            .collect();
        let button = self.app_menu_anchor.get();
        let at = below(button);
        self.menu_open += 1;
        cx.spawn_in(window, async move |this, cx| {
            let action: Option<Box<dyn gpui::Action>> = ui::menu::show(&host, items, at, false, cx).await;
            this.update(cx, |b, _| b.menu_open = b.menu_open.saturating_sub(1)).ok();
            if let Some(action) = action {
                this.update_in(cx, |_, window, cx| window.dispatch_action(action, cx)).ok();
            }
        })
        .detach();
    }

    /// Runs a live folder command of the command bar on the active tab's folder.
    pub(crate) fn on_active_folder(&mut self, command: browser_core::palette::Command, window: &mut Window, cx: &mut Context<Self>) {
        use browser_core::palette::Command as C;
        let Some((folder, _)) = live_folder::active_folder(&self.model) else { return };
        match command {
            C::MakeLiveFolder => self.run(Cmd::MakeLive(folder), window, cx),
            C::OpenLiveSource => self.run(Cmd::OpenLiveSource(folder), window, cx),
            C::StopLiveFolder => self.run(Cmd::StopLive(folder), window, cx),
            _ => {}
        }
    }

    pub(crate) fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Cmd::Open(key) => self.switch_to(key, window, cx),
            Cmd::Reload(key) => {
                self.activate(key, window, cx);
                self.reload(cx);
            }
            Cmd::Duplicate(key) => self.duplicate_tab(key, window, cx),
            Cmd::CopyLink(key, clean) => self.copy_link(key, clean, cx),
            Cmd::GoToHistory(key, offset, url) => self.go_to_history(key, offset, &url),
            Cmd::TogglePin(key) => self.toggle_pin_tab(key, cx),
            Cmd::ToggleTile(key) => {
                if let Some((kind, end)) = self.model.tile_toggle(key) {
                    self.move_tab(key, kind, None, end, cx);
                }
            }
            Cmd::MoveToSpace(key, ix) => self.move_to_space(key, ix, window, cx),
            Cmd::Close(key) => self.close_tab(key, window, cx),
            Cmd::CloseOthers(key) => {
                let keys = self.model.ephemeral_keys().into_iter().filter(|k| *k != key).collect();
                self.close_tabs(keys, window, cx);
            }
            Cmd::CloseBelow(key) => {
                let keys = browser_core::sidebar::tabs_below(&self.model, key);
                self.close_tabs(keys, window, cx);
            }
            Cmd::Organize(o) => match o {
                browser_core::sidebar::Organize::NewGroup => self.new_group(self.model.active, window, cx),
                browser_core::sidebar::Organize::NewFolder => self.new_folder(None, window, cx),
                browser_core::sidebar::Organize::CleanUp => self.clean_up_tabs(cx),
                browser_core::sidebar::Organize::GroupWithAssistant => self.group_tabs_with_assistant(window, cx),
                browser_core::sidebar::Organize::TidyTitles => self.tidy_titles_with_assistant(window, cx),
            },
            Cmd::CloseDuplicates => {
                let keys = self.duplicate_tabs();
                self.close_tabs(keys, window, cx);
            }
            Cmd::NewTab => self.new_tab_page(window, cx),
            Cmd::ReopenClosed => self.reopen_closed_tab(window, cx),
            Cmd::NewFolder(parent) => self.new_folder(parent, window, cx),
            Cmd::ToggleSidebar => self.toggle_sidebar(cx),
            Cmd::AutoHideSidebar => self.set_pref(Pref::AutoHideSidebar, !self.pref(Pref::AutoHideSidebar), cx),
            Cmd::CloseAll => self.close_all_tabs(window, cx),
            Cmd::DeleteFolder(id) => self.confirm_delete_folder(id, window, cx),
            Cmd::MakeLive(id) => self.begin_rename(RenameTarget::LiveSource(id), window, cx),
            Cmd::OpenLiveSource(id) => {
                if let Some(source) = live_folder::source_of(&self.model, id) {
                    self.open_link_tab(source.url(), true, window, cx);
                }
            }
            Cmd::StopLive(id) => {
                if live_folder::stop(&mut self.model, &self.core, id) {
                    Self::sync_other_windows(cx);
                }
            }
            Cmd::NewSpace => self.new_space(window, cx),
            Cmd::DeleteSpace(ix) => self.confirm_delete_space(ix, window, cx),
            Cmd::HideSpace(ix, hidden) => self.hide_space(ix, hidden, window, cx),
            Cmd::CompactToolbar(on) => {
                self.set_pref(Pref::SidebarToolbar, false, cx);
                self.set_pref(Pref::CompactToolbar, on, cx);
            }
            Cmd::SidebarToolbar(on) => self.set_pref(Pref::SidebarToolbar, on, cx),
            Cmd::Library => self.toggle_library(window, cx),
            Cmd::SwitchSpace(ix) => self.switch_space(ix, window, cx),
            Cmd::SidebarChats(on) => self.set_pref(Pref::SidebarChats, on, cx),
            Cmd::SidebarBookmarks(on) => self.set_pref(Pref::SidebarBookmarks, on, cx),
            Cmd::Bar(profile, id, action) => {
                if self.model.profile() != Some(profile) {
                    return;
                }
                use BarAction as A;
                let mark = self.bookmarks.iter().find(|m| m.id == id).cloned();
                if id != 0 && mark.is_none() {
                    return;
                }
                let folder = mark.as_ref().is_some_and(|m| m.url.is_none());
                let dest = if folder { Some(id) } else { mark.as_ref().and_then(|m| m.parent_id) };
                if !matches!(action, A::Edit | A::Add(_)) {
                    self.close_bar(cx);
                }
                match action {
                    A::Html => self.import_html(window, cx),
                    A::Hide => self.set_pref(Pref::BookmarkBar, false, cx),
                    A::Clipboard(cut) => {
                        self.bar.clipboard = Some((profile, id, cut));
                        if !cut
                            && !profile.0
                            && let Some(url) = mark.and_then(|m| m.url)
                        {
                            cx.write_to_clipboard(ClipboardItem::new_string(url));
                        }
                    }
                    A::Paste => {
                        if let Some((p, source, cut)) = self.bar.clipboard
                            && p == profile
                        {
                            let db = self.store(p.0);
                            if cut {
                                if db.move_bookmark(source, dest).is_ok() {
                                    self.bar.clipboard = None;
                                }
                            } else {
                                db.copy_bookmark_tree(p.1, source, dest, now()).ok();
                            }
                            self.reload_bookmarks(cx);
                        }
                    }
                    A::Delete => {
                        if folder && self.bookmarks.iter().any(|m| m.parent_id == Some(id)) {
                            self.confirm("Excluir esta pasta e todos os favoritos dentro dela?", window, cx, move |b, _, cx| {
                                if b.model.profile() == Some(profile) {
                                    b.delete_bookmark(id, cx);
                                }
                            });
                        } else {
                            self.delete_bookmark(id, cx);
                        }
                    }
                    A::Add(folder) => self.edit_bar(None, dest, folder, window, cx),
                    A::Tabs | A::Group | A::Window | A::Private => {
                        let urls = self
                            .bookmarks
                            .iter()
                            .filter(|m| if folder { m.parent_id == Some(id) } else { m.id == id })
                            .filter_map(|m| Url::parse(m.url.as_deref()?).ok())
                            .collect::<Vec<_>>();
                        if matches!(action, A::Window | A::Private) {
                            let private = profile.0 || matches!(action, A::Private);
                            cx.defer(move |cx| {
                                if let Some(handle) =
                                    crate::shared::open_new_window(if private { super::WindowStart::Private } else { super::WindowStart::Saved }, cx)
                                {
                                    handle
                                        .update(cx, |b, w, cx| {
                                            if b.model.private() == private {
                                                for url in urls {
                                                    b.new_tab(&url, w, cx);
                                                }
                                            }
                                        })
                                        .ok();
                                }
                            });
                        } else {
                            let group = if matches!(action, A::Group) {
                                self.model.current_space().and_then(|s| self.store(profile.0).create_group(s.space.id, &bar_label(mark.as_ref().unwrap())).ok())
                            } else {
                                None
                            };
                            for url in urls {
                                let before = self.model.active;
                                self.new_tab(&url, window, cx);
                                if let Some(g) = &group
                                    && let Some(key) = self.model.active.filter(|k| Some(*k) != before)
                                {
                                    self.set_tab_group(key, Some(g.id), cx);
                                }
                            }
                        }
                    }
                    BarAction::Open => {
                        if let Some(url) = mark.and_then(|m| m.url) {
                            self.open_url(&url, window, cx);
                        }
                    }
                    BarAction::Edit => self.edit_bar(Some(id), dest, folder, window, cx),
                    BarAction::Manage => self.open_library(crate::library::Page::Bookmarks(Some(id)), None, window, cx),
                    BarAction::Promote => self.bookmark_to_top(id, cx),
                    BarAction::Step(left) => {
                        if let Some((target, place)) = browser_core::bookmarks::step(&self.bookmarks, id, left) {
                            self.drop_bookmark(id, target, place, cx);
                        }
                    }
                    BarAction::File(folder) => self.move_bookmark(id, Some(folder), cx),
                    BarAction::NewFolder => {
                        if let Some(child) = self.new_bookmark_folder(Some(id), cx) {
                            self.show_library(Some(child), window, cx);
                        }
                    }
                }
            }
            Cmd::ManageBookmarks => {
                self.close_bar(cx);
                self.manage_marks(window, cx);
            }
            Cmd::QuickLink(command, ix) => self.quick_link_command(command, ix, window, cx),
            Cmd::Settings => self.open_settings_pane(SettingsPane::Appearance, window, cx),
            Cmd::Rename(target) => self.begin_rename(target, window, cx),
            Cmd::ChangeIcon(target) => self.begin_icon(target, window, cx),
            Cmd::EditSpace(ix) => self.open_space_card(Some(ix), window, cx),
            Cmd::ShareSpace(ix) => self.share_space(ix, window, cx),
            Cmd::ShareAllSpaces => self.share_all_spaces(window, cx),
            Cmd::ImportSpace => self.import_space(window, cx),
            Cmd::NewGroup(tab) => self.new_group(tab, window, cx),
            Cmd::SetGroup(key, group) => self.set_tab_group(key, group, cx),
            Cmd::NewTabInGroup(id) => self.new_tab_in_group(id, window, cx),
            Cmd::Ungroup(id) => self.ungroup(id, cx),
            Cmd::CloseGroup(id) => self.close_group(id, window, cx),
            Cmd::Group(cmd) => self.run_group(cmd, cx),
            Cmd::Bookmark(key) => {
                if let Some(id) = self.bookmark_tab(Some(key), cx) {
                    self.show_library(Some(id), window, cx);
                }
            }
            Cmd::BookmarkAll => self.bookmark_all_tabs(cx),
            Cmd::NewProfile => self.open_profile_editor(None, window, cx),
            Cmd::EditProfile(id) => self.open_profile_editor(Some(id), window, cx),
            Cmd::ToggleMute(key) => self.toggle_site_muted(key, cx),
            Cmd::ResetTitle(key) => self.reset_tab_title(key, cx),
            Cmd::ReturnToPinned(key) => self.return_to_pinned(key, window, cx),
            Cmd::SetPinnedUrl(key) => self.set_pinned_url(key, cx),
            Cmd::Sleep(keys) => self.sleep_tabs(keys, cx),
            Cmd::SiteSettings => self.toggle_site_settings(window, cx),
            Cmd::EditSiteScript => self.edit_site_script(window, cx),
            Cmd::ProfileShield(level) => {
                if self.current_loaded().is_some_and(|rt| rt.profile.shield_level != level) {
                    self.set_profile_shield(level, window, cx);
                }
            }
            Cmd::PasteAndGo => {
                self.open_command(super::CommandMode::Current, window, cx);
                self.command.update(cx, |input, cx| input.paste_and_go(window, cx));
            }
            Cmd::Split(key) => self.split_with(key, window, cx),
            Cmd::LeaveSplit(key) => self.leave_split(key, window, cx),
            Cmd::RotateSplit(key) => self.rotate_split(key, cx),
            Cmd::CloseSplit(key) => self.close_split(key, cx),
            Cmd::SwitchWebEngine(key, engine) => self.switch_web_engine(key, engine, window, cx),
        }
    }

    pub(crate) fn tab_url(&self, key: TabKey) -> Option<String> {
        self.views.get(&key).and_then(|v| v.url()).map(String::from).or_else(|| self.model.tab(key).map(|t| t.url.clone()))
    }

    /// What reopening a tab needs; called before an unpinned tab is deleted.
    pub(super) fn closed_tab(&self, tab: &Tab, key: TabKey) -> ClosedTab {
        let url = self.tab_url(key).unwrap_or_else(|| tab.url.clone());
        let restorable = self.level_for_tab(key, &url).policy().save_interaction_state;
        let live = self.views.get(&key).and_then(|v| v.interaction_state());
        let state = live.or_else(|| self.store(key.private).interaction_state(tab.id).ok().flatten()).filter(|_| restorable);
        let group = tab.group_id.and_then(|id| Some((id, self.model.groups.iter().find(|g| g.id == id)?.name.clone())));
        ClosedTab { url, title: tab.title.clone(), state, position: tab.position, group, web_engine: tab.web_engine }
    }

    pub fn reopen_closed_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reopen_closed(None, window, cx);
    }

    /// Reopens the entry with `serial`, or the newest one.
    pub fn reopen_closed(&mut self, serial: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let entry = match serial {
            Some(serial) => self.model.closed_tabs.take(serial, &self.model.spaces),
            None => self.model.closed_tabs.pop(&self.model.spaces),
        };
        let Some((ix, closed)) = entry else { return };
        if ix != self.model.space_ix {
            self.switch_space(ix, window, cx);
        }
        let private = closed.private;
        let last = closed.restore(&self.core);
        self.reload_space();
        match last {
            Some(id) => self.activate(TabKey { private, id }, window, cx),
            None => cx.notify(),
        }
    }

    pub fn duplicate_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = self.tab_url(key).and_then(|u| Url::parse(&u).ok()) {
            let engine = self.model.tab(key).and_then(|t| t.web_engine);
            // A copy of a file the user opened shows that file too.
            if self.page(key).opened_file.as_ref() == Some(&url) && !self.model.burner_shown() {
                self.new_file_tab(&url, engine, window, cx);
            } else {
                self.new_tab_in(&url, engine, browser_core::tabs::Opened::Typed, window, cx);
            }
            if let Some(copy) = self.model.active.filter(|k| *k != key) {
                self.model.place_copy(&self.core, copy, key);
                self.reload_space();
                cx.notify();
            }
        }
    }

    /// Copies the tab's URL, with `clean` without its tracking parameters, which count on the tab's Shield card.
    pub fn copy_link(&mut self, key: TabKey, clean: bool, cx: &mut Context<Self>) {
        let Some(url) = self.tab_url(key) else { return };
        let (url, removed) = if clean { shield::url_clean::clean_link(&url) } else { (url, 0) };
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
        crate::haptics::play(browser_core::haptics::Event::Copied, cx);
        if let Some(profile_id) = self.profile_of(key).filter(|_| removed > 0) {
            let host = Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned));
            self.count_shield(key.private, profile_id, Counter::TrackingParams, removed, host.as_deref(), cx);
        }
        let text = match removed {
            0 => "Link copied".to_owned(),
            1 => "Link copied, 1 tracking parameter removed".to_owned(),
            n => format!("Link copied, {n} tracking parameters removed"),
        };
        self.show_toast_as(browser_core::toast::Tone::Success, text, None, cx);
    }

    pub fn toggle_pin_tab(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if let Some((kind, end)) = self.model.pin_toggle(key) {
            self.move_tab(key, kind, None, end, cx);
        }
    }

    pub(crate) fn close_tabs(&mut self, keys: Vec<TabKey>, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.is_window(window) {
            self.in_main(window, cx, move |b, window, cx| b.close_tabs(keys, window, cx));
            return;
        }
        self.tab_switcher = None;
        self.close_batch(keys, None, window, cx);
    }

    /// Closes the tabs as one entry of the reopen stack and offers to undo it. The space reloads
    /// once, and the next active tab is the nearest one that stays open.
    pub(crate) fn close_batch(&mut self, keys: Vec<TabKey>, group: Option<ClosedGroup>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((private, profile_id, space_id)) = self.model.current_space().map(|s| (s.private, s.space.profile_id, s.space.id)) else { return };
        // Closing the burner's tab leaves the burner, so whether it was shown is read first.
        let burner = self.model.burner_shown();
        let active = self.model.active.filter(|a| keys.contains(a));
        // A split that keeps two panes keeps the focus too.
        let next =
            active.and_then(|a| self.splits.heir(a, &keys).or_else(|| self.model.close_neighbour(a, &keys, self.pref(crate::prefs::Pref::ClosePrevious))));
        self.hide_hover_card(cx);
        let mut tabs: Vec<ClosedTab> = keys.iter().filter_map(|key| self.close_one(*key, cx)).collect();
        self.reload_space();
        if burner && !tabs.is_empty() {
            self.leave_burner(window, cx);
        } else if active.is_some() && self.model.active.is_none() {
            // An unloaded pinned tab stays listed and must not be picked straight back.
            let next = next.filter(|k| self.model.tab(*k).is_some() && !crate::shared::live_elsewhere(*k, cx));
            match next.or_else(|| self.model.pick(|k| keys.contains(&k) || crate::shared::live_elsewhere(k, cx))) {
                Some(next) => self.activate(next, window, cx),
                None => {
                    self.model.active = None;
                    if let Some(host) = &self.host {
                        host.focus();
                    }
                    self.refocus = true;
                }
            }
        }
        // SQLite reuses a deleted tab's id, so no other window may keep a view under it.
        Self::sync_other_windows(cx);
        cx.notify();
        tabs.sort_by_key(|t| t.position);
        // A burner tab never goes on the reopen stack, nor does a group closed in the burner.
        if burner || (tabs.is_empty() && group.is_none()) {
            return;
        }
        let text = browser_core::toast::closed(group.is_some(), tabs.len());
        let serial = self.model.push_closed(Closed { private, profile_id, space_id, tabs, group });
        self.show_toast_as(browser_core::toast::Tone::Undo, text, Some(crate::toast::Action::Undo(serial)), cx);
    }

    /// Archives the tabs unused for longer than Settings › Browsing › Tabs allows; the number archived.
    pub(crate) fn archive_unused_tabs(&mut self, cx: &mut Context<Self>) -> usize {
        let Some(max_age) = crate::prefs::archive_after(&self.core.disk) else { return 0 };
        let (core, now) = (self.core.clone(), now());
        let archives = self.model.archive_unused(&core, max_age, now);
        let changed = !archives.is_empty();
        let mut archived = 0;
        for archive in archives {
            archived += archive.stale().len();
            let private = archive.private();
            let urls = archive.stale().iter().map(|t| self.tab_url(TabKey { private, id: t.id }).unwrap_or_else(|| t.url.clone())).collect();
            let emptied = archive.run(&core, now, urls, |key| {
                self.discard_tab(key, cx);
            });
            self.forget_groups(private, &emptied, cx);
        }
        if changed {
            self.reload_space();
            self.reload_bookmarks(cx);
            Self::sync_other_windows(cx);
        }
        archived
    }

    /// Sorts the space's loose tabs into groups by what each page is and archives tabs unused for
    /// longer than Settings › Browsing › Tabs allows, all on this device.
    pub fn clean_up_tabs(&mut self, cx: &mut Context<Self>) {
        if self.model.burner_shown() {
            return;
        }
        let archived = self.archive_unused_tabs(cx);
        let Some((private, space_id)) = self.model.current_space().map(|s| (s.private, s.space.id)) else { return };
        let store = self.store(private);
        let (tabs, groups) = match (store.tabs(space_id), store.groups(space_id)) {
            (Ok(tabs), Ok(groups)) => (tabs, groups),
            (Err(e), _) | (_, Err(e)) => {
                eprintln!("tarn: Clean Up could not read the space: {e}");
                return self.show_toast_as(browser_core::toast::Tone::Warning, "Could not sort the tabs", None, cx);
            }
        };
        let sort = browser_core::cleanup::plan(&tabs, &groups, |t| self.tab_url(TabKey { private, id: t.id }).unwrap_or_else(|| t.url.clone()));
        self.apply_sort(private, space_id, &sort, archived, cx);
    }

    /// Applies a Clean Up sort, own or the assistant's, with Undo in the window and its toast.
    pub(crate) fn apply_sort(&mut self, private: bool, space_id: Id, sort: &browser_core::cleanup::Sort, archived: usize, cx: &mut Context<Self>) {
        let applied = if sort.changed { browser_core::cleanup::apply(self.store(private), space_id, sort).map(Some) } else { Ok(None) };
        if let Err(e) = &applied {
            eprintln!("tarn: Clean Up could not sort the tabs: {e}");
        }
        let text = sort.summary(applied.is_ok(), archived, crate::prefs::archive_after(&self.core.disk).is_some());
        let tone = if applied.is_ok() { browser_core::toast::Tone::Info } else { browser_core::toast::Tone::Warning };
        let undo = applied.ok().flatten();
        if let Some(undo) = &undo {
            self.model.undo.push(Step::CleanUp(undo.clone()), private);
        }
        if sort.changed {
            self.arm_reflow();
            self.reload_space();
            Self::sync_other_windows(cx);
        }
        self.show_toast_as(tone, text, undo.map(|undo| crate::toast::Action::UndoSort(Box::new((private, undo)))), cx);
        cx.notify();
    }

    /// The rows Tidy or its Undo move glide to their new places.
    fn arm_reflow(&self) {
        if !self.pref(Pref::ReduceMotion) {
            self.motion.reflow.borrow_mut().arm(std::time::Instant::now());
        }
    }

    /// Undo that no text field took: the page's own while it has the focus, else the window's
    /// newest close, Clean Up or sidebar move.
    pub(crate) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) {
            #[cfg(windows)]
            self.edit_page(engine::chromium::EditCommand::Undo, window);
            return;
        }
        if let Some(step) = self.model.pop_undo(&self.core) {
            self.run_undo(step, false, window, cx);
        }
    }

    /// Takes back `step`, from Undo or a toast's Undo button; `private` is the space a Clean Up ran in.
    pub(crate) fn run_undo(&mut self, step: Step, private: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.model.undo.forget(&step);
        match step {
            Step::Closed(serial) => self.reopen_closed(Some(serial), window, cx),
            Step::CleanUp(undo) => self.undo_sort((private, undo), cx),
            Step::Moved(from) => {
                from.revert(&mut self.model, &self.core);
                self.reload_space();
                Self::sync_other_windows(cx);
                cx.notify();
            }
        }
    }

    /// Puts back what Clean Up sorted, in whichever space it sorted.
    pub(crate) fn undo_sort(&mut self, (private, undo): (bool, browser_core::cleanup::Undo), cx: &mut Context<Self>) {
        match browser_core::cleanup::undo(self.store(private), &undo) {
            Ok(dropped) => self.forget_groups(private, &dropped, cx),
            Err(e) => {
                eprintln!("tarn: Clean Up could not undo the sort: {e}");
                self.show_toast_as(browser_core::toast::Tone::Warning, undo.failed(), None, cx);
            }
        }
        self.arm_reflow();
        self.reload_space();
        Self::sync_other_windows(cx);
    }

    pub fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.model.ephemeral_keys();
        self.close_tabs(keys, window, cx);
    }

    /// Drops a tab's live state and its row without remembering it as closed.
    pub(crate) fn discard_tab(&mut self, key: TabKey, cx: &mut Context<Self>) -> bool {
        let was_active = self.model.active == Some(key);
        self.splits.leave(key);
        self.hibernate(key, cx);
        self.pages.remove(&key);
        was_active
    }

    pub fn move_to_space(&mut self, key: TabKey, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.model.tab(key).cloned().filter(|_| self.model.same_profile(&self.core, key, ix)) else { return };
        let url = self.tab_url(key).unwrap_or(tab.url);
        let was_active = self.discard_tab(key, cx);
        self.model.move_to_space(&self.core, key, ix, &url);
        self.reload_space();
        if was_active {
            self.pick_active(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn tear_off(&mut self, key: TabKey, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.model.tab(key).cloned() else { return };
        let url = self.tab_url(key).unwrap_or(tab.url);
        let Some(torn) = self.model.tear_off(&self.core, key, &url, self.pref(Pref::TearOffTemporary)) else { return };
        self.reload_space();
        if torn.confined.is_some() {
            Self::sync_other_windows(cx);
        }
        let [x, y, width, height] = crate::shared::window_frame(window);
        let (space_id, active_tab_id) = torn.place(&self.core);
        let row = SavedWindow {
            web_engine: self.saved.web_engine,
            x: x + f64::from(at.x) - 120.,
            y: y + f64::from(at.y) - 20.,
            width,
            height,
            space_id,
            active_tab_id,
            ..Default::default()
        };
        let (from, display) = (window.window_handle().downcast::<Browser>(), window.display(cx).map(|d| d.id()));
        cx.defer(move |cx| crate::shared::open_torn(torn, row, display, from, cx));
        cx.notify();
    }

    fn confirm(&mut self, message: &str, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        let answer = window.prompt(PromptLevel::Warning, message, None, &["Delete", "Cancel"], cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |b, window, cx| then(b, window, cx)).ok();
            }
        })
        .detach();
    }

    fn confirm_delete_folder(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.model.folders.iter().find(|f| f.id == id) else { return };
        let count = self.model.folder_contents(id).0.len();
        if count == 0 {
            return self.delete_folder(id, window, cx);
        }
        let message = format!("Delete “{}” and the {count} tabs in it?", ui::text::bounded_title(&folder.name));
        self.confirm(&message, window, cx, move |b, window, cx| b.delete_folder(id, window, cx));
    }

    pub fn delete_folder(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some((private, _)) = self.model.profile() else { return };
        let (keys, tree) = self.model.folder_contents(id);
        let mut was_active = false;
        for key in keys {
            was_active |= self.discard_tab(key, cx);
        }
        self.store(private).delete_folder(id).ok();
        Self::sync_other_windows(cx);
        self.model.expanded.retain(|f| !tree.contains(f));
        self.reload_space();
        if was_active {
            self.pick_active(window, cx);
        }
        cx.notify();
    }

    /// Hides a space from the space bar, leaving it for a shown neighbour when it is the one in
    /// use, or shows it again.
    fn hide_space(&mut self, ix: usize, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.model.set_space_hidden(&self.core, ix, hidden) else { return };
        Self::sync_other_windows(cx);
        if let Some(next) = next {
            self.switch_space(next, window, cx);
        }
        cx.notify();
    }

    fn confirm_delete_space(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.model.spaces.get(ix).filter(|_| self.model.can_delete_space(ix)) else { return };
        let (private, id) = (space.private, space.space.id);
        let name = ui::text::bounded_title(&space.space.name);
        if let Some(profile) = self.model.profile_deleted_with(ix) {
            let owner = self.core.disk.profile(profile).map(|p| ui::text::bounded_title(&p.name)).unwrap_or_default();
            let message = format!(
                "Delete the space “{name}”? It is the last space of the profile “{owner}”, so the profile is deleted with it: its spaces, tabs and history, and its cookies and website data unless another profile shares them. This cannot be undone."
            );
            // Asked again on confirming: another window may have added a space to the profile.
            return self.confirm(&message, window, cx, move |b, window, cx| {
                let ix = b.model.spaces.iter().position(|s| (s.private, s.space.id) == (private, id));
                if ix.and_then(|ix| b.model.profile_deleted_with(ix)) == Some(profile) {
                    b.delete_profile(profile, window, cx);
                }
            });
        }
        let message = format!("Delete the space “{name}” and all its tabs?");
        self.confirm(&message, window, cx, move |b, window, cx| b.delete_space(private, id, window, cx));
    }

    pub fn delete_space(&mut self, private: bool, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some((keys, next)) = self.model.delete_space(&self.core, private, id) else { return };
        for key in keys {
            self.discard_tab(key, cx);
        }
        Self::sync_other_windows(cx);
        self.switch_space(next.unwrap_or(self.model.space_ix), window, cx);
    }

    pub(crate) fn apply_view_prefs(&self, cx: &gpui::App) {
        for (key, view) in &self.views {
            self.view_prefs(view);
            crate::agent::gate_view(*key, view, cx);
        }
        if let Some(peek) = &self.link_peek.view {
            peek.set_passkeys(self.pref(Pref::Passkeys) && self.model.agent_profile.is_none());
        }
    }

    pub(crate) fn view_prefs(&self, view: &engine::WebView) {
        view.set_gestures(self.pref(Pref::Gestures));
        view.set_passkeys(self.pref(Pref::Passkeys) && self.model.agent_profile.is_none());
        if self.agent_gate.is_some() {
            view.set_agent_gate(self.agent_gate.clone());
        }
    }

    /// The mouse's back and forward buttons, which web views ignore.
    pub(super) fn watch_navigation_buttons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = mpsc::unbounded();
        self.nav_buttons = self.host.as_ref().and_then(|h| h.on_navigation_buttons(move |back| drop(tx.unbounded_send(back))));
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Some(back) = rx.next().await {
                if this.update(cx, |b, _| if back { b.back() } else { b.forward() }).is_err() {
                    break;
                }
            }
        }));
        let (tx, mut rx) = mpsc::unbounded();
        self.page_pinch = self.host.as_ref().and_then(|h| h.on_page_pinch(move |scale| drop(tx.unbounded_send(scale))));
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Some(scale) = rx.next().await {
                if this.update_in(cx, |b, window, cx| b.page_pinched(scale, window, cx)).is_err() {
                    break;
                }
            }
        }));
        let (tx, mut rx) = mpsc::unbounded();
        self.page_clicks = self.host.as_ref().and_then(|h| h.on_page_mouse_down(move || drop(tx.unbounded_send(()))));
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while rx.next().await.is_some() {
                let saved = this.update(cx, |b, cx| {
                    b.commit_rename(cx);
                    cx.notify();
                });
                if saved.is_err() {
                    break;
                }
            }
        }));
    }
}

/// The lower left corner of a painted button, where a menu it opens drops from.
fn below(button: gpui::Bounds<gpui::Pixels>) -> Option<(f64, f64)> {
    (button.size.width > px(0.)).then(|| (f32::from(button.origin.x).into(), f32::from(button.bottom()).into()))
}

/// A menu entry's title, check mark and image, as `crate::menus` gives them.
type Marked = (String, bool, Option<engine::menu::Image>);

/// One of the app's menus as a native submenu with its shortcuts and the check marks the menu
/// bar would show, matched in order by title (`menubar::Dynamic::marks`); headings and commands
/// with nothing to do here (`idle`) are greyed, macOS-only commands and system menus left out, and so are
/// separators that would end up doubled or at an edge.
fn app_menu(
    menu: gpui::OwnedMenu,
    marks: &mut std::iter::Peekable<std::vec::IntoIter<Marked>>,
    idle: &dyn Fn(&dyn gpui::Action) -> bool,
    cx: &gpui::App,
) -> Item<Box<dyn gpui::Action>> {
    let mut items: Vec<Item<Box<dyn gpui::Action>>> = Vec::new();
    for item in menu.items {
        let next = match item {
            gpui::OwnedMenuItem::Separator => Item::Separator,
            gpui::OwnedMenuItem::Submenu(submenu) => {
                marks.next_if(|(title, ..)| *title == submenu.name.as_ref());
                app_menu(submenu, marks, idle, cx)
            }
            gpui::OwnedMenuItem::SystemMenu(_) => continue,
            gpui::OwnedMenuItem::Action { name, action, .. } if crate::shortcuts::macos_only(&*action) => {
                marks.next_if(|(title, ..)| *title == name);
                continue;
            }
            gpui::OwnedMenuItem::Action { name, action, .. } => {
                let (checked, image) = marks.next_if(|(title, ..)| *title == name).map_or((false, None), |(_, on, image)| (on, image));
                let idle = idle(&*action)
                    || action.partial_eq(&crate::menubar::Heading)
                    || (action.partial_eq(&crate::CheckForUpdates) && crate::shared::core(cx).updater.is_none())
                    || (action.partial_eq(&crate::RestartToUpdate)
                        && crate::shared::core(cx).updater.as_ref().and_then(platform::updater::Updater::ready_version).is_none());
                let keys = crate::shortcuts::keys(&*action, cx);
                Item::action(name, action).key(keys).checked(checked).enabled(!idle).image(image)
            }
        };
        if matches!(next, Item::Separator) && items.last().is_none_or(|last| matches!(last, Item::Separator)) {
            continue;
        }
        items.push(next);
    }
    if matches!(items.last(), Some(Item::Separator)) {
        items.pop();
    }
    Item::Submenu(menu.name.to_string(), items)
}
