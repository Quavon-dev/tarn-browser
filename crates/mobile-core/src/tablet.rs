// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tablet's window shows beside the phone's state: its layout, the sidebar's rows and what
//! the command card matches. `browser_core` arranges all of it.

use std::time::Instant;

use browser_core::command::{Section, address, host_of};
use browser_core::frame;
use browser_core::haptics::Event as Haptic;
use browser_core::layout::{self, Layout, TabPlacement};
use browser_core::live_folder;
use browser_core::palette::{self, Entry, Item};
use browser_core::prefs::{self, TileShape, ToolbarDesign};
use browser_core::sidebar::{self as bar, Organize, Row, RowKind, Snap};
use browser_core::split::{self, Divider, Share, Split};
use browser_core::suggest::{Page, rank_rows};
use browser_core::tabs::TabKey;
use browser_core::text::bounded_title;
use browser_core::theme_library as library;
use browser_core::type_scale::sentence_case;
use serde_json::{Value, json};
use store::Id;

use crate::clock::Change;
use crate::commands::{self, Row as Found};
use crate::data::Platform;
use crate::pointer;
use crate::session::{Field, Out, Session, haptic, show, tab_name};
use crate::shell::Shell;
use crate::side_lists;
use crate::state;

/// The layout the window shows: with the sidebar wherever there is room, unless the user picked
/// another. Touch, which only the Native Shell app has, stays stored for it and shows as Gestures.
pub(crate) fn layout<D: Platform>(s: &Shell<D>, (width, height): (f32, f32)) -> Layout {
    match layout::effective(Layout::chosen(&s.core.disk).unwrap_or(Layout::Mac), width, height) {
        Layout::Touch => Layout::Gesture,
        layout => layout,
    }
}

/// The layouts Settings offers in a window of this size.
pub(crate) fn offered((width, height): (f32, f32)) -> Vec<Layout> {
    Layout::offered(width, height).into_iter().filter(|l| *l != Layout::Touch).collect()
}

/// The parts of a tablet's window. One grown too small says so once.
pub(crate) fn parts<D: Platform>(session: &Session<D>) -> Vec<(&'static str, Value)> {
    let s = &session.shell;
    if s.sidebar_layout {
        vec![("tablet", window(session)), ("sidebar", sidebar(session))]
    } else if session.sent("tablet") {
        vec![("tablet", json!({ "shown": false }))]
    } else {
        Vec::new()
    }
}

fn window<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let top = s.new_tab_placement() == TabPlacement::Top;
    json!({
        "shown": true,
        "sidebar": s.sidebar_docked(),
        "address": if s.sidebar_chrome() { "sidebar" } else { "top" },
        "tabs": if top { "top" } else { "side" },
        "hint": "Search, enter address, or type > for commands",
        "strip": top.then(|| strip(s)),
        "split": s.shown_split().filter(|_| s.wide).map(|split| panes(s, split)),
        "switcher": crate::keys::switcher(session),
        "peeking": pointer::peeking(session),
        "card": pointer::card(session),
        "style": style(session),
    })
}

/// How the user wants the sidebar and what lies around the page to look.
fn style<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let tiles = match TileShape::new(s.switch_on(prefs::SMALL_TILES), s.switch_on(prefs::WIDE_TILES)) {
        TileShape::Square => "square",
        TileShape::Wide => "wide",
        TileShape::Compact => "compact",
    };
    json!({
        "tiles": tiles,
        "cards": s.switch_on(prefs::SIDEBAR_CARDS),
        "dots": s.switch_on(prefs::UNREAD_DOTS),
        "dim": s.switch_on(prefs::DIM_SLEEPING),
        "autoHide": s.switch_on(prefs::AUTO_HIDE_SIDEBAR),
        "slim": ToolbarDesign::of(&s.core.disk).slim(),
        "frame": frame::chosen(&s.core.disk).map(|margin| {
            let page = if session.look.glass.is_some() { 0 } else { margin };
            json!({ "page": page, "panes": margin, "corner": frame::page_radius(margin, session.look.tokens.radius[4]) })
        }),
    })
}

/// The frame Settings marks: without glass a page meets the window until the user picks one.
pub(crate) fn margin(store: &store::Store) -> u8 {
    frame::chosen(store).unwrap_or(if library::glass_on(store) { frame::DEFAULT } else { 0 })
}

/// The first sites of a closed group or folder, and how many tabs it holds.
fn holds<D: Platform>(s: &Shell<D>, (sites, count): (Vec<String>, usize)) -> Value {
    json!({ "sites": sites.iter().map(|url| state::icon(s, url)).filter(|icon| !icon.is_null()).collect::<Vec<_>>(), "count": count })
}

/// The tabs in a row across the top: the kept ones as icons, then the others, a split's together.
fn strip<D: Platform>(s: &Shell<D>) -> Value {
    let strip = bar::strip(&s.model);
    let tabs = strip.tabs.iter().filter_map(|key| s.splits.entry(*key, &strip.tabs)).map(|keys| keys.into_iter().map(tab_name).collect::<Vec<_>>());
    json!({ "pinned": strip.pinned.iter().map(|key| tab_name(*key)).collect::<Vec<_>>(), "tabs": tabs.collect::<Vec<_>>() })
}

/// The split on screen: each pane's place as shares of the page's room, with its address, and the lines between them.
pub(crate) fn panes<D: Platform>(s: &Shell<D>, split: &Split<TabKey>) -> Value {
    let act = |label: &str, call: Value| json!({ "label": label, "call": call });
    let panes = split.shares().into_iter().map(|(key, place)| {
        let url = s.named_url(key);
        let page = url::Url::parse(&url).ok();
        let host = page.as_ref().map(|page| address(page).0).unwrap_or_default();
        let (front, warned) = (s.model.active == Some(key), s.not_secure(key));
        let note = match s.pages.get(&key) {
            _ if front => None,
            _ if url.is_empty() => Some("New Tab"),
            Some(page) if page.load_failed => Some("This page could not be loaded"),
            Some(page) if state::warns(page) => Some("Tarn stopped this page"),
            _ => None,
        };
        let label = if url.is_empty() { "New Tab".into() } else { state::spoken(&host, warned) };
        json!({
            "tab": tab_name(key), "front": front, "place": place, "host": host, "label": label,
            "warning": warned.then_some("Not Secure"), "secure": s.secure(key), "note": note,
            "acts": [act("Remove from Split View", json!({ "do": "split", "act": "leave", "tab": tab_name(key) })), act("Close Tab", json!({ "do": "close", "tab": tab_name(key) }))],
        })
    });
    let line = |(divider, line): (Divider, Share)| json!({ "divider": if divider == Divider::Column { "column" } else { "row" }, "line": line });
    json!({ "panes": panes.collect::<Vec<_>>(), "dividers": split.dividers().into_iter().map(line).collect::<Vec<_>>() })
}

enum Aim {
    Swap(TabKey),
    Join(TabKey),
    Beside(bool),
}

/// What dropping `dragged` on the pages does, at shares of their room from the left and the top.
fn aim<D: Platform>(s: &Shell<D>, dragged: TabKey, (x, y): (f32, f32)) -> Option<(Aim, &'static str, Share)> {
    if !s.wide {
        return None;
    }
    if let Some(split) = s.shown_split() {
        let places = split.layout();
        let ix = split::pane_at(&places, x, y)?;
        let target = split.panes()[ix];
        let label = s.splits.drop_label(target, dragged)?;
        return Some((if split.panes().contains(&dragged) { Aim::Swap(target) } else { Aim::Join(target) }, label, places[ix]));
    }
    let before = s.splits.drop_side(s.model.active, dragged, x)?;
    Some((Aim::Beside(before), split::side_label(before), split::layout(2, 0.5, 0.5, false)[usize::from(!before)]))
}

fn split_call<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let share = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
    let Some(active) = session.shell.model.active else { return Out::default() };
    match call["act"].as_str() {
        Some("resize") => {
            let divider = if call["divider"] == "row" { Divider::Row } else { Divider::Column };
            let moved = session.shell.splits.resize(active, divider, share("share"));
            return if moved { Out::of(Change::Screen) } else { Out::default() };
        }
        Some("even") => return session.done(|s| _ = s.splits.equalise(active)),
        Some("close") => return session.done(|s| _ = s.splits.close(active)),
        _ => {}
    }
    let Some(dragged) = session.named(call) else { return Out::default() };
    if call["act"] == "leave" {
        return session.done(|s| s.leave_split(dragged));
    }
    let found = aim(&session.shell, dragged, (share("x"), share("y")));
    if call["act"] != "drop" {
        let out = session.snapped(found.as_ref().map(|_| Snap::Split));
        return Out { result: found.map_or(Value::Null, |(_, label, place)| json!({ "label": label, "place": place })), ..out };
    }
    session.snap = None;
    let Some((aim, ..)) = found else { return Out::default() };
    session
        .done(|s| match aim {
            Aim::Swap(target) => _ = s.splits.swap(dragged, target),
            Aim::Beside(before) => s.drop_beside(dragged, before),
            Aim::Join(target) => {
                if s.splits.join(target, dragged) {
                    s.activate(dragged);
                }
            }
        })
        .ask(haptic(Haptic::Snap))
}

fn sidebar<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let mut rows = bar::sidebar(&s.model, &s.splits);
    let fresh = s.model.active.filter(|_| state::empty(s)).map(RowKind::Tab).is_some_and(|new| {
        let all = rows.loose.len();
        rows.loose.retain(|row| row.kind != new);
        rows.loose.len() < all
    });
    let group = |(id, rows): &(Id, Vec<Row>)| {
        let group = s.model.groups.iter().find(|g| g.id == *id)?;
        Some(
            json!({ "id": id, "name": bounded_title(&group.name), "icon": group.icon, "open": !group.collapsed, "rows": lines(s, rows), "holds": group.collapsed.then(|| holds(s, bar::group_summary(&s.model, *id))) }),
        )
    };
    let dots = bar::space_dots(&s.model, bar::SPACE_DOTS_TARGETS, |_| true);
    let lists = [side_lists::chats(s, &session.lists), side_lists::bookmarks(s, &session.lists)].into_iter();
    let act = |label: &str, act: &str| json!({ "label": label, "call": { "do": "panelAct", "act": act } });
    let acts = [bar::cleanable(&s.model).then(|| act("Tidy", "cleanUp")), (!s.model.ephemeral_keys().is_empty()).then(|| act("Clear", "closeAll"))];
    json!({
        "title": s.model.current_space().map(|c| bounded_title(&c.space.name)),
        "fresh": fresh,
        "pins": !s.model.burner_shown(),
        "tiles": rows.tiles.iter().map(|key| tab_name(*key)).collect::<Vec<_>>(),
        "pinned": rows.pinned.iter().flat_map(|block| lines(s, block)).collect::<Vec<_>>(),
        "top": rows.top.as_ref().and_then(group),
        "groups": rows.groups.iter().filter_map(group).collect::<Vec<_>>(),
        "loose": lines(s, &rows.loose),
        "lists": lists.filter(|list| !list.is_null()).collect::<Vec<_>>(),
        "playing": s.player.shown(&[]).filter(|(_, state)| state.playing).map(|(key, _)| tab_name(key)),
        "ring": s.ring(),
        "acts": acts.into_iter().flatten().collect::<Vec<_>>(),
        "dots": { "spaces": dots.dots, "current": dots.current, "more": dots.more },
    })
}

fn lines<D: Platform>(s: &Shell<D>, rows: &[Row]) -> Vec<Value> {
    let line = |row: &Row| {
        match &row.kind {
        RowKind::Tab(key) => Some(json!({ "kind": "tab", "tabs": [tab_name(*key)], "depth": row.depth })),
        RowKind::Split(keys) => Some(json!({ "kind": "split", "tabs": keys.iter().map(|key| tab_name(*key)).collect::<Vec<_>>(), "depth": row.depth })),
        RowKind::Folder(id) => s.model.folders.iter().find(|f| f.id == *id).map(|folder| {
            let open = s.model.expanded.contains(id);
            json!({ "kind": "folder", "id": id, "name": bounded_title(&folder.name), "icon": folder.icon, "open": open, "depth": row.depth, "holds": (!open).then(|| holds(s, bar::folder_summary(&s.model, &browser_core::tabs::folder_tree(&s.model.folders, *id)))) })
        }),
    }
    };
    rows.iter().filter_map(line).collect()
}

/// What the command card lists for `text`: the tabs that match, best first, then the commands.
pub(crate) fn found<D: Platform>(session: &Session<D>, text: &str) -> Vec<(Section, Vec<Found>)> {
    let s = &session.shell;
    let listing = palette::listing(text);
    let tabs = &s.model.tabs;
    let pages: Vec<Page> = tabs.iter().map(Page::from).collect();
    let ranked = if listing || palette::sectioned(text) {
        Vec::new()
    } else {
        rank_rows(text, &pages, tabs.len(), |ix| s.model.active == Some(s.model.key(&tabs[ix])), browser_core::now())
    };
    let switch =
        ranked.into_iter().map(|ix| Found::Item(Entry { item: Item::Tab(tabs[ix].id), label: s.tab_title(s.model.key(&tabs[ix])), detail: String::new() }));
    [(Section::SwitchTo, switch.collect::<Vec<_>>()), (Section::Commands, commands::found(session, text))]
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .collect()
}

/// The command card's sections, each row with what choosing it does; `more` where it has further actions.
pub(crate) fn sections<D: Platform>(s: &Shell<D>, field: &Field) -> Value {
    let row = |at: usize, entry: &Entry| {
        let url = match &entry.item {
            Item::Tab(id) => s.tab_url(TabKey { private: s.model.private(), id: *id }),
            Item::Bookmark(url) | Item::History(url) => url.clone(),
            Item::Command(_) => String::new(),
        };
        let does = palette::actions(&entry.item, &[]);
        let glyph = if matches!(entry.item, Item::Command(_)) { "sparkles" } else { "globe" };
        json!({
            "id": format!("s{at}"), "icon": state::icon(s, &url), "glyph": glyph, "label": entry.label,
            "detail": host_of(&url).unwrap_or_default(), "does": does.first().map(|(name, _)| name), "more": does.len() > 1,
        })
    };
    let section = |section: &Section, rows: Vec<Value>| json!({ "title": sentence_case(section.title()), "rows": rows });
    let mut at = 0..;
    if palette::sectioned(&field.text) {
        return field.sections.iter().map(|(title, rows)| section(title, rows.iter().zip(&mut at).map(|(entry, at)| row(at, entry)).collect())).collect();
    }
    let found = |(found, at): (&Found, usize)| match found {
        Found::Item(entry) => row(at, entry),
        Found::Extension(label, _) => {
            json!({ "id": format!("s{at}"), "icon": null, "glyph": "puzzle", "label": label, "detail": "", "does": "Run", "more": false })
        }
    };
    field.found.iter().map(|(title, rows)| section(title, rows.iter().zip(&mut at).map(found).collect())).collect()
}

const RENAME: (&str, &str) = ("rename", "Rename\u{2026}");
const ICON: (&str, &str) = ("icon", "Change Icon\u{2026}");

fn rows<D: Platform>(s: &Shell<D>, call: &Value) -> Vec<(&'static str, &'static str)> {
    if let Some(rows) = side_lists::menu(s, call) {
        return rows;
    }
    let id = call["id"].as_i64().unwrap_or_default();
    match call["on"].as_str() {
        Some("folder") if s.model.folders.iter().any(|f| f.id == id) => {
            let live = if live_folder::source_of(&s.model, id).is_some() {
                &[("openSource", live_folder::OPEN_SOURCE), ("stopLive", live_folder::STOP)][..]
            } else if live_folder::offered(&s.model) {
                &[("makeLive", live_folder::MAKE_LIVE)][..]
            } else {
                &[]
            };
            [RENAME, ICON, ("newSubfolder", "New Subfolder")].iter().chain(live).chain(&[("deleteFolder", "Delete Folder\u{2026}")]).copied().collect()
        }
        Some("group") if s.model.groups.iter().any(|g| g.id == id) => {
            vec![RENAME, ICON, ("newTabInGroup", "New Tab in Group"), ("ungroup", "Ungroup"), ("closeGroup", "Close Group")]
        }
        Some("space") => bar::organize(bar::cleanable(&s.model), s.model.assistant_offered(&s.core, None), bar::tidy_offered(&s.model, &s.core))
            .into_iter()
            .map(|(label, organize)| match organize {
                Organize::NewGroup => ("newGroup", label),
                Organize::NewFolder => ("newFolder", label),
                Organize::CleanUp => ("cleanUp", label),
                Organize::GroupWithAssistant => ("group", label),
                Organize::TidyTitles => ("tidy", label),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The question before a folder goes with what is in it.
pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<(String, &'static str, &'static str)> {
    let id = call["id"].as_i64().filter(|_| call["act"] == "deleteFolder")?;
    let (tabs, folders) = s.model.folder_contents(id);
    (!tabs.is_empty() || folders.len() > 1).then(|| ("Delete this folder?".into(), "Its tabs and subfolders are deleted too.", "Delete"))
}

pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let id = call["id"].as_i64().unwrap_or_default();
    match call["do"].as_str() {
        Some("sidebar") => return session.done(Shell::toggle_sidebar),
        Some("split") => return split_call(session, call),
        Some("tabsOnTop") => return session.done(Shell::toggle_tabs_on_top),
        Some("sidebarMenu") => {
            let rows = rows(&session.shell, call).into_iter().map(|(id, label)| json!({ "id": id, "label": label, "enabled": true }));
            return Out { result: rows.collect(), ..Out::default() };
        }
        _ => {}
    }
    if let Some(out) = side_lists::run(session, call) {
        return out;
    }
    if let Some(typed) = call["source"].as_str().filter(|_| call["act"] == "makeLive") {
        let made = live_folder::make_live(&mut session.shell.model, &session.shell.core, id, typed);
        return Out { result: json!((!made).then_some(live_folder::REFUSED)), ..Out::of(Change::Data) };
    }
    let Some((act, _)) = rows(&session.shell, call).into_iter().find(|(act, _)| call["act"] == *act) else { return Out::default() };
    match act {
        "rename" => Out { result: json!("rename"), ..Out::default() },
        "icon" => Out { result: json!({ "icons": browser_core::icon::SYMBOLS }), ..Out::default() },
        "makeLive" => Out { result: json!({ "source": live_folder::PROMPT }), ..Out::default() },
        "group" | "tidy" => crate::assistant::run(session, &json!({ "act": act }), now),
        "openSource" => session.open_live_source(id),
        "stopLive" => session.done(|s| s.stop_live_folder(id)),
        "newTabInGroup" => session
            .done(|s| {
                if let Some(key) = s.new_tab(None) {
                    bar::set_group(&mut s.model, &s.core, key, Some(id));
                }
            })
            .ask(show("page")),
        "closeGroup" => session.done(|s| s.close_group(id)),
        "deleteFolder" => session.done(|s| s.delete_folder(id)),
        _ => session.done(|s| match act {
            "newSubfolder" => drop(bar::new_folder(&mut s.model, &s.core, Some(id))),
            "newFolder" => drop(bar::new_folder(&mut s.model, &s.core, None)),
            "newGroup" => {
                let active = s.model.active;
                bar::new_group(&mut s.model, &s.core, active);
            }
            "ungroup" => drop(bar::remove_group(&mut s.model, &s.core, id, true)),
            _ => s.clean_up(),
        }),
    }
}

impl<D: Platform> Shell<D> {
    fn delete_folder(&mut self, id: Id) {
        let (keys, _) = self.model.folder_contents(id);
        let active = self.model.active.is_some_and(|a| keys.contains(&a));
        if !bar::delete_folder(&mut self.model, &self.core, id) {
            return;
        }
        for key in &keys {
            self.forget(*key);
        }
        if active {
            self.model.active = None;
            match self.model.pick(|k| keys.contains(&k)) {
                Some(next) => self.activate(next),
                None => drop(self.new_tab(None)),
            }
        }
    }
}
