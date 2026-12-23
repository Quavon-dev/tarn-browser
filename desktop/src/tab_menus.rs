//! The menus of the sidebar: a tab's, a folder's, a group's and the list's own. What a tab's menu
//! offers is the core's (`browser_core::tab_menu`), the same on every client.

use browser_core::tab_menu::{self, Command as C};
use browser_core::tabs::TabKey;
use rune::{Align, Side, Tx};
use store::{Id, TabKind, WebEngine};

use crate::keys::Command;
use crate::menus::{Entry, Item, command_item, open};
use crate::state::State;
use crate::state::sidebar::Subject;

const WIDTH: f32 = 260.0;

pub fn tab(s: &mut State, key: TabKey, anchor: String, tx: &mut Tx) {
    if let Some(menu) = tab_state(s, key) {
        show(s, key, anchor, tab_menu::items(&menu, |_| true), s.tear_off_label(key).is_some(), tx);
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
        engine: (!key.private).then(|| (view.engine, s.can_use_chromium(key) || view.engine == WebEngine::Chromium)),
        split: s.splits.menu(s.model.active, key),
        split_view: true,
        burner: s.model.burner_shown(),
        custom_title: !t.custom_title.is_empty(),
        drift: s.model.return_url(key, &t.url).and_then(|u| u.host_str().map(name)),
        drifted: s.model.pinned_drift(key, &t.url).is_some(),
        grouped: t.group_id.is_some(),
        muted: s.pages.get(&key).map(|p| p.is_muted()),
        sleepable: !elsewhere(&key),
        sleep_others: s.model.other_tabs(key).iter().any(|k| !elsewhere(k)),
        others: s.model.ephemeral_keys().iter().any(|k| *k != key),
        below: !s.model.tabs_below(key).is_empty(),
        spaces: s.model.move_targets(&s.core, key).into_iter().map(|ix| (ix, name(&s.model.spaces[ix].space.name))).collect(),
        groups: s.model.groups.iter().filter(|g| Some(g.id) != t.group_id).map(|g| (g.id, name(&g.name))).collect(),
    })
}

/// Lists `items`; a submenu opens in the menu's place.
/// `window` adds the way to a window of its own.
fn show(s: &mut State, key: TabKey, anchor: String, items: Vec<tab_menu::Item>, window: bool, tx: &mut Tx) {
    let mut entries: Vec<Entry> = items
        .iter()
        .enumerate()
        .map(|(i, item)| match item {
            tab_menu::Item::Separator => Entry::Separator,
            tab_menu::Item::Submenu(name, _) => Entry::Item(Item::new(i.to_string(), *name).more()),
            tab_menu::Item::Command(c, label, enabled, _) => {
                let hint = bound(*c).filter(|_| s.model.active == Some(key)).and_then(|c| s.bindings.get(c));
                let row = Item::new(i.to_string(), title(*c, label)).enabled(*enabled).keys(hint);
                Entry::Item(match icon(*c) {
                    Some(icon) => row.icon(icon),
                    None => row,
                })
            }
        })
        .collect();
    if window {
        let row = Item::new("window", "Move to New Window").icon("app-window");
        entries.extend([Entry::Separator, Entry::Item(row)]);
    }
    let at = anchor.clone();
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, tx| match picked.parse::<usize>().ok().and_then(|i| items.get(i)) {
        Some(tab_menu::Item::Submenu(_, inner)) => show(s, key, at.clone(), inner.clone(), false, tx),
        Some(tab_menu::Item::Command(c, ..)) => run(s, key, *c, tx),
        None if picked == "window" => s.tear_off(key, None, tx),
        _ => {}
    });
}

/// The shell calls the tiles Favorites and the engine's site switch a tab's.
fn title(c: C, label: &str) -> String {
    match c {
        C::ToggleTile => label.replace("Tiles", "Favorites"),
        C::ToggleMute => label.replace("Site", "Tab"),
        C::Unload => "Put to Sleep".to_owned(),
        _ => label.to_owned(),
    }
}

fn icon(c: C) -> Option<&'static str> {
    Some(match c {
        C::Reload | C::SwitchEngine => "reload",
        C::CopyLink => "link",
        C::Bookmark => "bookmark",
        C::ToggleTile => "star",
        C::Rename => "pencil",
        C::Sleep | C::Unload => "moon",
        C::Close => "close",
        C::NewGroup => "plus",
        C::Split => "columns-2",
        _ => return None,
    })
}

fn bound(c: C) -> Option<Command> {
    Some(match c {
        C::Reload => Command::Reload,
        C::CopyCleanLink => Command::CopyClean,
        C::Bookmark => Command::BookmarkPage,
        C::Split | C::CloseSplit => Command::ToggleSplit,
        C::LeaveSplit => Command::LeaveSplit,
        C::RotateSplit => Command::RotateSplit,
        C::TogglePin => Command::PinTab,
        C::ToggleMute => Command::MuteTab,
        C::Close | C::Unload => Command::CloseTab,
        _ => return None,
    })
}

fn run(s: &mut State, key: TabKey, c: C, tx: &mut Tx) {
    let url = s.model.tab(key).map(|t| t.url.clone()).unwrap_or_default();
    match c {
        C::Reload => s.with_page(|p| p.reload()),
        C::Open => s.select_key(key),
        C::Duplicate => s.duplicate(key),
        C::SwitchEngine => s.switch_engine(key),
        C::CopyLink => tx.copy(url),
        C::CopyCleanLink => tx.copy(shield::url_clean::clean_link(&url).0),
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
        C::ToggleMute => s.toggle_mute(key),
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
    let mut entries: Vec<Entry> = s.model.groups.iter().map(|g| Entry::Item(Item::new(g.id.to_string(), g.name.clone()))).collect();
    if !entries.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.push(Entry::Item(Item::new("new", "New Group").icon("plus")));
    open(s, tx, "toolbar", Side::Bottom, Align::Center, WIDTH, entries, move |s, id, _| match id.parse::<Id>() {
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
        entries.push(Entry::Item(Item::new("stop", live_folder::STOP)));
        entries.push(Entry::Separator);
    } else if live_folder::offered(&s.model) {
        entries.push(Entry::Item(Item::new("live", live_folder::MAKE_LIVE)));
        entries.push(Entry::Separator);
    }
    entries.push(Entry::Item(Item::new("delete", "Delete Folder…").icon("trash")));
    let at = anchor.clone();
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, tx| match picked {
        "rename" => s.begin_rename(Subject::Folder(id)),
        "icon" => s.begin_style(Subject::Folder(id)),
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
        Entry::Item(Item::new("keep", "Cancel")),
    ];
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, _| {
        if picked == "delete" {
            s.delete_folder(id);
        }
    });
}

pub fn group(s: &mut State, id: Id, anchor: String, tx: &mut Tx) {
    let Some(at) = s.model.groups.iter().position(|g| g.id == id) else { return };
    let entries = vec![
        Entry::Item(Item::new("rename", "Rename").icon("pencil")),
        Entry::Item(Item::new("style", "Colour and Icon…").icon("palette")),
        Entry::Item(Item::new("tab", "New Tab in Group").icon("plus")),
        Entry::Separator,
        Entry::Item(Item::new("up", "Move Up").enabled(at > 0)),
        Entry::Item(Item::new("down", "Move Down").enabled(at + 1 < s.model.groups.len())),
        Entry::Separator,
        Entry::Item(Item::new("ungroup", "Ungroup")),
        Entry::Item(Item::new("close", "Close Group").icon("close")),
    ];
    open(s, tx, anchor, Side::Right, Align::Start, WIDTH, entries, move |s, picked, _| match picked {
        "rename" => s.begin_rename(Subject::Group(id)),
        "style" => s.begin_style(Subject::Group(id)),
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
