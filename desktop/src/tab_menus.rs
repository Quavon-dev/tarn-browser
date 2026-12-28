// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The menus of the sidebar: a tab's, a folder's, a group's and the list's own. What a tab's menu
//! offers is the core's (`browser_core::tab_menu`), the same on every client.

use browser_core::icon::SYMBOLS;
use browser_core::tab_menu::{self, Command as C};
use browser_core::tabs::TabKey;
use rune::{Align, Side, Tx};
use store::{Id, TabKind, WebEngine};

use crate::keys::Command;
use crate::menus::{Entry, Item, command_item, open};
use crate::state::State;
use crate::state::sidebar::Subject;
use crate::state::spaces::COLOURS;

const WIDTH: f32 = 260.0;

pub fn tab(s: &mut State, key: TabKey, anchor: String, tx: &mut Tx) {
    if let Some(menu) = tab_state(s, key) {
        show(s, key, anchor, tab_menu::items(&menu, |c| c != C::Sleep || menu.kind == TabKind::Ephemeral), s.tear_off_label(key).is_some(), tx);
    }
}

fn tab_state(s: &State, key: TabKey) -> Option<tab_menu::Tab> {
    let (t, view) = (s.model.tab(key)?, s.tab(key)?);
    let name = |n: &str| browser_core::text::bounded_title(n);
    let elsewhere = |k: &TabKey| s.sleeping(*k) || s.model.active == Some(*k) || s.splits.contains(*k);
    Some(tab_menu::Tab {
        kind: t.kind,
        foreign: s.model.foreign(key),
        active: s.model.active == Some(key),
        has_link: !t.url.is_empty(),
        engine: (cfg!(target_os = "macos") && !key.private).then(|| (view.engine, s.can_use_chromium(key) || view.engine == WebEngine::Chromium)),
        split: s.splits.menu(s.model.active, key),
        split_view: true,
        burner: s.model.burner_shown(),
        custom_title: !t.custom_title.is_empty(),
        drift: s.model.return_url(key, &t.url).and_then(|u| u.host_str().map(name)),
        drifted: s.model.pinned_drift(key, &t.url).is_some(),
        grouped: t.group_id.is_some(),
        muted: s.site_muted(key),
        sleepable: !elsewhere(&key),
        sleep_others: s.model.other_tabs(key).iter().any(|k| !elsewhere(k)),
        others: s.model.ephemeral_keys().iter().any(|k| *k != key),
        below: !s.model.tabs_below(key).is_empty(),
        spaces: s.model.move_targets(&s.core, key).into_iter().map(|ix| (ix, name(&s.model.spaces[ix].space.name))).collect(),
        groups: s.model.groups.iter().filter(|g| Some(g.id) != t.group_id).map(|g| (g.id, name(&g.name))).collect(),
    })
}

/// Lists `items`; `window` adds the way to a window of its own.
fn show(s: &mut State, key: TabKey, anchor: String, items: Vec<tab_menu::Item>, window: bool, tx: &mut Tx) {
    let mut entries = listed(s, key, &items);
    if window {
        let row = Item::new("window", "Move to New Window").icon("app-window");
        entries.extend([Entry::Separator, Entry::Item(row)]);
    }
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, chosen(key, items));
}

fn chosen(key: TabKey, items: Vec<tab_menu::Item>) -> impl Fn(&mut State, &str, &mut Tx) + 'static {
    move |s, picked, tx| match picked.parse::<usize>().ok().and_then(|i| items.get(i)) {
        Some(tab_menu::Item::Command(c, ..)) => run(s, key, *c, tx),
        None if picked == "window" => s.tear_off(key, None, tx),
        _ => {}
    }
}

fn listed(s: &State, key: TabKey, items: &[tab_menu::Item]) -> Vec<Entry> {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| match item {
            tab_menu::Item::Separator => Entry::Separator,
            tab_menu::Item::Submenu(name, inner) => {
                Entry::Item(Item::new(i.to_string(), *name).icon(submenu_icon(inner)).submenu(listed(s, key, inner), chosen(key, inner.clone())))
            }
            tab_menu::Item::Command(c, label, enabled, _) => {
                let hint = bound(*c).filter(|_| s.model.active == Some(key)).and_then(|c| s.bindings.get(c));
                Entry::Item(Item::new(i.to_string(), title(*c, label)).icon(icon(*c)).enabled(*enabled).keys(hint))
            }
        })
        .collect()
}

/// The shell calls the tiles Favorites. Closing a pinned tab puts it to sleep, so it has no second row
/// for that.
fn title(c: C, label: &str) -> String {
    match c {
        C::ToggleTile => label.replace("Tiles", "Favorites"),
        C::Unload => "Sleep Tab".to_owned(),
        _ => label.to_owned(),
    }
}

fn icon(c: C) -> &'static str {
    match c {
        C::Open => "arrow-up-right",
        C::Reload | C::SwitchEngine | C::RotateSplit => "reload",
        C::Duplicate => "copy",
        C::CopyLink => "link",
        C::CopyCleanLink => "broom-sparkles",
        C::Bookmark => "bookmark",
        C::Split => "columns-2",
        C::LeaveSplit => "square",
        C::TogglePin => "pin",
        C::ToggleTile => "star",
        C::Rename => "pencil",
        C::ResetTitle | C::ReturnToPinned => "undo-2",
        C::SetPinnedUrl => "map-pin",
        C::MoveToSpace(_) => "layout-grid",
        C::AddToGroup(_) => "group",
        C::NewGroup => "plus",
        C::RemoveFromGroup => "minus",
        C::ToggleMute => "volume-x",
        C::Sleep | C::SleepOthers | C::Unload => "moon",
        C::Close | C::CloseSplit | C::CloseOthers => "close",
        C::CloseBelow => "arrow-down",
    }
}

fn submenu_icon(inner: &[tab_menu::Item]) -> &'static str {
    match inner.first() {
        Some(tab_menu::Item::Command(C::NewGroup, ..)) => "group",
        Some(tab_menu::Item::Command(c, ..)) => icon(*c),
        _ => "ellipsis",
    }
}

fn bound(c: C) -> Option<Command> {
    Some(match c {
        C::Reload => Command::Reload,
        C::CopyLink => Command::CopyLink,
        C::Duplicate => Command::DuplicateTab,
        C::CopyCleanLink => Command::CopyClean,
        C::Bookmark => Command::BookmarkPage,
        C::Split | C::CloseSplit => Command::ToggleSplit,
        C::LeaveSplit => Command::LeaveSplit,
        C::RotateSplit => Command::RotateSplit,
        C::TogglePin => Command::PinTab,
        C::ToggleMute => Command::MuteSite,
        C::Close | C::Unload => Command::CloseTab,
        _ => return None,
    })
}

fn run(s: &mut State, key: TabKey, c: C, tx: &mut Tx) {
    match c {
        C::Reload => s.reload_page(),
        C::Open => s.select_key(key),
        C::Duplicate => s.duplicate(key),
        C::SwitchEngine => s.switch_engine(key),
        C::CopyLink | C::CopyCleanLink => s.copy_link(key, c == C::CopyCleanLink, tx),
        C::Bookmark => s.toggle_bookmark(key),
        C::Split => s.split_with(Some(key)),
        C::LeaveSplit => s.leave_split(key),
        C::RotateSplit => s.rotate_split(key),
        C::CloseSplit => s.close_split(key),
        C::TogglePin => s.toggle_pin(key),
        C::ToggleTile => s.toggle_tile(key),
        C::Rename => s.begin_rename(Subject::Tab(key)),
        C::ResetTitle => s.rename_tab(key, ""),
        C::ReturnToPinned => s.pinned_url(key, false),
        C::SetPinnedUrl => s.pinned_url(key, true),
        C::MoveToSpace(ix) => s.move_to_space(key, ix),
        C::AddToGroup(id) => s.set_group(key, Some(id)),
        C::NewGroup => s.new_group(Some(key)),
        C::RemoveFromGroup => s.set_group(key, None),
        C::ToggleMute => s.mute_site_of(key),
        C::Sleep => s.sleep(vec![key]),
        C::SleepOthers => s.sleep_others(key),
        C::Unload | C::Close => s.close_tab(key),
        C::CloseOthers => s.close_others(key),
        C::CloseBelow => s.close_batch(s.model.tabs_below(key)),
    }
}

/// The groups the shown tab can join, from the command palette.
pub fn add_to_group(s: &mut State, key: TabKey, tx: &mut Tx) {
    if s.model.tab(key).is_none_or(|t| t.kind != TabKind::Ephemeral) {
        return s.show_toast("Unpin the tab first to put it in a group");
    }
    let mut entries = vec![Entry::Header("Add to Group".into())];
    entries.extend(s.model.groups.iter().map(|g| Entry::Item(Item::new(g.id.to_string(), g.name.clone()).icon("group"))));
    if entries.len() > 1 {
        entries.push(Entry::Separator);
    }
    entries.push(Entry::Item(Item::new("new", "New Group").icon("plus")));
    let (at, align) = crate::menus::address_or_top(s);
    open(s, tx, at, Side::Bottom, align, WIDTH, entries, move |s, id, _| match id.parse::<Id>() {
        Ok(id) => s.set_group(key, Some(id)),
        Err(_) => s.new_group(Some(key)),
    });
}

pub fn folder(s: &mut State, id: Id, anchor: String, tx: &mut Tx) {
    use browser_core::live_folder;
    let mut entries = vec![
        Entry::Item(Item::new("rename", "Rename").icon("pencil")),
        Entry::Item(Item::new("icon", "Change Icon…").icon("palette")),
        Entry::Item(Item::new("inside", "New Subfolder").icon("folder-plus")),
        Entry::Separator,
    ];
    if live_folder::source_of(&s.model, id).is_some() {
        entries.push(Entry::Item(Item::new("source", live_folder::OPEN_SOURCE).icon("reload")));
        entries.push(Entry::Item(Item::new("stop", live_folder::STOP).icon("pause")));
        entries.push(Entry::Separator);
    } else if live_folder::offered(&s.model) {
        entries.push(Entry::Item(Item::new("live", live_folder::MAKE_LIVE).icon("zap")));
        entries.push(Entry::Separator);
    }
    entries.push(Entry::Item(Item::new("delete", "Delete Folder…").icon("trash")));
    let at = anchor.clone();
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, tx| match picked {
        "rename" => s.begin_rename(Subject::Folder(id)),
        "icon" => style(s, Subject::Folder(id), tx),
        "inside" => s.new_folder(Some(id)),
        "live" => s.ask_live_source(Some(id)),
        "source" => s.open_live_source(id),
        "stop" => s.stop_live(id),
        "delete" => delete_folder(s, id, at.clone(), tx),
        _ => {}
    });
}

/// Deleting a folder takes its pinned tabs with it for good, so one that holds any asks first.
fn delete_folder(s: &mut State, id: Id, anchor: String, tx: &mut Tx) {
    let count = s.model.folder_contents(id).0.len();
    if count == 0 {
        return s.delete_folder(id);
    }
    let tabs = if count == 1 { "Its tab goes too".to_owned() } else { format!("Its {count} tabs go too") };
    let entries = vec![
        Entry::Header(tabs),
        Entry::Item(Item::new("delete", "Delete Folder and Tabs").icon("trash").destructive()),
        Entry::Item(Item::new("keep", "Cancel").icon("close")),
    ];
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, _| {
        if picked == "delete" {
            s.delete_folder(id);
        }
    });
}

/// Opens the card for a colour and icon, with the keyboard on the one chosen now.
fn style(s: &mut State, subject: Subject, tx: &mut Tx) {
    s.begin_style(subject);
    let at = match subject {
        Subject::Group(id) => {
            let now = s.model.groups.iter().find(|g| g.id == id).map_or("", |g| &g.color);
            format!("group-colour-{}", COLOURS.iter().find(|c| **c == now).unwrap_or(&COLOURS[0]))
        }
        _ => {
            let now = s.icon_of(subject).unwrap_or_default();
            format!("symbol-{}", SYMBOLS.iter().find(|n| **n == now).unwrap_or(&SYMBOLS[0]))
        }
    };
    let ring = tx.focus_visible();
    tx.focus_when_shown(at, ring);
}

pub fn group(s: &mut State, id: Id, anchor: String, tx: &mut Tx) {
    let Some(at) = s.model.groups.iter().position(|g| g.id == id) else { return };
    let entries = vec![
        Entry::Item(Item::new("rename", "Rename").icon("pencil")),
        Entry::Item(Item::new("style", "Colour and Icon…").icon("palette")),
        Entry::Item(Item::new("tab", "New Tab in Group").icon("plus")),
        Entry::Separator,
        Entry::Item(Item::new("up", "Move Up").icon("arrow-up").enabled(at > 0)),
        Entry::Item(Item::new("down", "Move Down").icon("arrow-down").enabled(at + 1 < s.model.groups.len())),
        Entry::Separator,
        Entry::Item(Item::new("ungroup", "Ungroup").icon("minus")),
        Entry::Item(Item::new("close", "Close Group").icon("close")),
    ];
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, tx| match picked {
        "rename" => s.begin_rename(Subject::Group(id)),
        "style" => style(s, Subject::Group(id), tx),
        "tab" => s.new_tab_in_group(id),
        "up" => s.move_group(id, -1),
        "down" => s.move_group(id, 1),
        "ungroup" => s.ungroup(id),
        "close" => s.close_group(id),
        _ => {}
    });
}

/// The menu of the list itself: making folders and groups, and putting tabs in order.
pub fn list(s: &mut State, anchor: &str, tx: &mut Tx) {
    let mut entries: Vec<Entry> = [Command::NewFolder, Command::NewGroup].map(|c| command_item(s, c)).into();
    if s.cleanable() {
        entries.push(command_item(s, Command::CleanUp));
        if s.assistant_allowed() {
            entries.push(command_item(s, Command::GroupWithAssistant));
        }
    }
    if browser_core::sidebar::tidy_offered(&s.model, &s.core) {
        entries.push(command_item(s, Command::TidyTitles));
    }
    entries.push(Entry::Separator);
    entries.extend([Command::FindInTabs, Command::Recent].map(|c| command_item(s, c)));
    entries.push(Entry::Separator);
    entries.extend([Command::CloseDuplicates, Command::CloseAll].map(|c| command_item(s, c)));
    open(s, tx, anchor, Side::Bottom, Align::Start, WIDTH, entries, crate::menus::run_item);
}

/// What can be done to the split shown, from its button in the toolbar.
pub fn split(s: &mut State, tx: &mut Tx) {
    let entries = [Command::SwapPanes, Command::RotateSplit, Command::LeaveSplit, Command::ToggleSplit].map(|c| command_item(s, c)).into();
    open(s, tx, "split-menu", Side::Bottom, Align::End, WIDTH, entries, crate::menus::run_item);
}
