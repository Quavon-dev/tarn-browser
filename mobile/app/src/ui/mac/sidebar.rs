// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;
use tarn_nsh_shared::glass::{Liquid, backdrop};
use tarn_nsh_shared::motion::Smooth;

use browser_core::bookmarks::{SidebarFolders, SidebarRow};
use browser_core::prefs::{DIM_SLEEPING, SIDEBAR_BOOKMARKS, SIDEBAR_CARDS, SIDEBAR_CHATS, SMALL_TILES, TileShape, UNREAD_DOTS, WIDE_TILES};
use browser_core::sidebar::{self as bar, DropAt, Row, RowKind, Swipe};
use browser_core::tab_menu;
use browser_core::tabs::TabKey;
use nsh_base::{button, input};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use store::{Id, TabKind};
use tarn_nsh_shared::controls::{site_tile, tip};
use tarn_nsh_shared::icons as glyphs;
use tarn_nsh_shared::motion::{self, SWEEP, popping, spinner, spring_in};
use tarn_nsh_shared::panes::Pane;
use tarn_nsh_shared::popover::{self as pop, Anchor};
use tarn_nsh_shared::sidebar::{
    BUTTON, CLOSE_GAP, CLOSE_WIDTH, GLYPH, INDENT, INNER_PAD, MARGIN, MENU_WIDTH, ROW_INSET, STATE_GLYPH, TILE_GAP, TILE_SPACING, WIDTH, chosen_icon,
    glyph_button, group_avatar, group_color, menu_check, menu_heading, menu_item, menu_list, menu_separator, progress_ring, tile_grid,
};

use super::super::{AppShell, Screen, Ui, bars, panels};
use crate::theme::{Paint, TEXT, TEXT_SMALL, Theme, themed};

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Tab(TabKey),
    Folder(Id),
    Group(Id),
    Space,
    Organize,
    FolderIcon(Id),
    GroupIcon(Id),
    LiveSource(Id),
    Chats,
    Bookmarks,
    Bookmark(Id),
    Profile,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Spot {
    Tab(TabKey),
    Folder(Id),
    Group(Id),
    Tiles,
    Pinned,
    Loose,
}

/// What Settings › Appearance › Design picks.
#[derive(Clone, Copy, PartialEq, Default)]
struct Look {
    cards: bool,
    chats: bool,
    bookmarks: bool,
    tiles: TileShape,
    dots: bool,
    dim: bool,
}

fn look(ui: Ui) -> Memo<Look> {
    computed(move || {
        ui.read_data(|s| Look {
            cards: s.switch_on(SIDEBAR_CARDS),
            chats: s.switch_on(SIDEBAR_CHATS),
            bookmarks: s.switch_on(SIDEBAR_BOOKMARKS),
            tiles: TileShape::new(s.switch_on(SMALL_TILES), s.switch_on(WIDE_TILES)),
            dots: s.switch_on(UNREAD_DOTS),
            dim: s.switch_on(DIM_SLEEPING),
        })
    })
}

#[derive(Clone, Copy)]
struct Bar {
    ui: Ui,
    look: Memo<Look>,
    chats_open: Signal<bool>,
    bookmarks_open: Signal<bool>,
    folders: Stored<SidebarFolders>,
    menu: Signal<Option<(Target, Point<Points>)>>,
    layout: Memo<bar::Sidebar>,
    renaming: Signal<Option<TabKey>>,
    pointer: Signal<bool>,
    slid: Signal<Option<TabKey>>,
    spots: Stored<HashMap<Spot, ElementRef>>,
    /// The tab list's scroll offset when its loose rows were last chosen, and its height.
    seen: Signal<(f32, f32)>,
    dragged: Signal<Option<TabKey>>,
}

fn act(ui: Ui, f: impl FnOnce(&mut AppShell)) {
    ui.act(|s| {
        f(s);
        Vec::new()
    });
}

fn activate(ui: Ui, key: TabKey) {
    act(ui, |s| s.activate(key));
    ui.show(Screen::Browse);
}

pub(super) fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

fn asleep(s: &AppShell, key: TabKey) -> bool {
    s.model.active != Some(key) && !s.model.lifecycle.live().any(|k| k == key)
}

fn tab_icon(ui: Ui, key: TabKey, size: f32, spin: f32) -> AnyElement {
    let loading = computed(move || ui.read(|s| s.pages.get(&key).is_some_and(|p| p.loading)));
    let state = computed(move || {
        let (icon, host, asleep) = ui.read(|s| {
            let url = s.tab_url(key);
            (s.site_icon(&url), host(&url), asleep(s, key))
        });
        ui.on_screen.with(|o| {
            let face = o.faces.entry(key).or_default();
            (face.icon, face.host) = (icon.clone(), host.clone());
        });
        (icon, host, asleep)
    });
    let built = Cell::new(false);
    dynamic(move || {
        let glyph = if loading.get() && !untracked(tarn_nsh_shared::motion::reduced) {
            view().text_color(Theme::space_label).child(spinner(spin, glyphs::icon(glyphs::RELOAD, spin)))
        } else {
            view().child(dynamic(move || {
                let (icon, host, asleep) = state.get();
                site_tile(icon, &host, size).opacity(if asleep && ui.read_data(|s| s.switch_on(DIM_SLEEPING)) { 0.4_f32 } else { 1. })
            }))
        };
        if built.replace(true) { popping(glyph) } else { glyph }.into_element()
    })
}

fn open_menu(bar: Bar, target: Target, at: Point<Points>) {
    bar.menu.set(Some((target, at)));
}

fn menu_anchor(bar: Bar, target: Target) -> AnyElement {
    dynamic(move || {
        let at = bar.menu.with(|m| m.filter(|(t, _)| *t == target).map(|(_, at)| at))?;
        let point = element_ref();
        let menu = view().p_1().child(untracked(|| menu_items(bar, target)));
        // The footer's menus open upwards.
        let anchor = match target {
            Target::Profile => Anchor::Above(point, Align::End),
            Target::Space => Anchor::Above(point, Align::Start),
            _ => Anchor::Below(point, Align::Start),
        };
        Some(view().absolute().left(px(at.x.0)).top(px(at.y.0)).w(px(0.)).h(px(0.)).element_ref(&point).child(pop::popover(
            anchor,
            MENU_WIDTH,
            move || bar.menu.set(None),
            menu,
        )))
    })
}

fn item(bar: Bar, name: impl Into<String>, enabled: bool, run: impl Fn(Ui) + 'static) -> AnyElement {
    menu_item(name, enabled, move || {
        bar.menu.set(None);
        run(bar.ui);
    })
    .into_element()
}

fn menu_items(bar: Bar, target: Target) -> View {
    match target {
        Target::FolderIcon(_) | Target::GroupIcon(_) => return icon_picker(bar, target),
        Target::LiveSource(id) => return live_source_field(bar, id),
        _ => {}
    }
    menu_list(move || view().flex_col().children(menu_entries(bar, target)))
}

fn menu_entries(bar: Bar, target: Target) -> Vec<AnyElement> {
    match target {
        Target::Tab(key) => tab_items(bar, key),
        Target::Folder(id) => folder_items(bar, id),
        Target::Group(id) => group_items(bar, id),
        Target::Space => space_items(bar),
        Target::Organize => organize_items(bar),
        Target::Chats => vec![
            item(bar, "Hide Chats in Sidebar", true, |ui| act(ui, |s| s.set_switch(SIDEBAR_CHATS, false))),
            menu_separator().into_element(),
            item(bar, "Customize in Settings…", true, |ui| open_settings(ui, Pane::Appearance)),
        ],
        Target::Bookmark(id) => {
            let marks = bar.ui.read(|s| s.bookmarks());
            let can = |up| browser_core::bookmarks::step(&marks, id, up).is_some();
            vec![
                item(bar, "Move Up", can(true), move |ui| act(ui, |s| s.step_bookmark(id, true))),
                item(bar, "Move Down", can(false), move |ui| act(ui, |s| s.step_bookmark(id, false))),
                menu_separator().into_element(),
                item(bar, "Manage Bookmarks", true, |ui| ui.show(Screen::Bookmarks(None))),
            ]
        }
        Target::Bookmarks => vec![
            item(bar, "Manage Bookmarks", true, |ui| ui.show(Screen::Bookmarks(None))),
            item(bar, "Hide Bookmarks in Sidebar", true, |ui| act(ui, |s| s.set_switch(SIDEBAR_BOOKMARKS, false))),
            menu_separator().into_element(),
            item(bar, "Customize in Settings…", true, |ui| open_settings(ui, Pane::Appearance)),
        ],
        Target::Profile => profile_items(bar),
        Target::FolderIcon(_) | Target::GroupIcon(_) | Target::LiveSource(_) => Vec::new(),
    }
}

fn tab_items(bar: Bar, key: TabKey) -> Vec<AnyElement> {
    let ui = bar.ui;
    let Some(tab) = ui.read(|s| {
        let t = s.model.tab(key)?;
        Some(tab_menu::Tab {
            kind: t.kind,
            active: s.model.active == Some(key),
            has_link: s.web_link_of(key).is_some(),
            engine: None,
            split: s.splits.menu(s.model.active, key),
            split_view: ui.wide(),
            burner: s.model.burner_shown(),
            custom_title: !t.custom_title.is_empty(),
            drift: s.return_url(key).and_then(|u| u.host_str().map(browser_core::text::bounded_title)),
            drifted: s.model.pinned_drift(key, &s.tab_url(key)).is_some(),
            grouped: t.group_id.is_some(),
            muted: s.can_mute(key).then(|| s.tab_muted(key)),
            sleepable: false,
            sleep_others: false,
            others: !bar::other_unpinned(&s.model, key).is_empty(),
            below: !bar::tabs_below(&s.model, key).is_empty(),
            spaces: if s.in_burner() { Vec::new() } else { s.move_targets(key) },
            groups: s.model.groups.iter().filter(|g| Some(g.id) != t.group_id).map(|g| (g.id, g.name.clone())).collect(),
        })
    }) else {
        return Vec::new();
    };
    tab_entries(bar, key, tab_menu::items(&tab, offered))
}

fn offered(command: tab_menu::Command) -> bool {
    use tab_menu::Command as C;
    !matches!(command, C::SwitchEngine | C::RotateSplit | C::CloseSplit | C::Sleep | C::SleepOthers)
}

fn tab_entries(bar: Bar, key: TabKey, items: Vec<tab_menu::Item>) -> Vec<AnyElement> {
    items
        .into_iter()
        .flat_map(|entry| match entry {
            tab_menu::Item::Command(command, label, enabled, _) => vec![item(bar, label, enabled, move |ui| run_tab(bar, ui, key, command))],
            tab_menu::Item::Submenu(name, inner) => std::iter::once(menu_heading(name).into_element()).chain(tab_entries(bar, key, inner)).collect(),
            tab_menu::Item::Separator => vec![menu_separator().into_element()],
        })
        .collect()
}

fn run_tab(bar: Bar, ui: Ui, key: TabKey, command: tab_menu::Command) {
    use tab_menu::Command as C;
    match command {
        C::Reload => ui.act(|s| s.active_command("reload", serde_json::Value::Null)),
        C::Open => activate(ui, key),
        C::Duplicate => {
            act(ui, |s| {
                let url = s.tab_url(key);
                s.new_tab(Some(&url));
            });
            ui.show(Screen::Browse);
        }
        C::CopyLink => ui.copy_link(Some(key), false),
        C::CopyCleanLink => ui.copy_link(Some(key), true),
        C::Split => {
            act(ui, |s| s.split_with(key));
            ui.show(Screen::Browse);
        }
        C::LeaveSplit => act(ui, |s| s.leave_split(key)),
        C::TogglePin => act(ui, |s| s.toggle_pin(key)),
        C::ToggleTile => act(ui, |s| {
            bar::toggle_tile(&mut s.model, &s.core, key);
        }),
        C::Rename => bar.renaming.set(Some(key)),
        C::ToggleMute => ui.act(|s| s.toggle_site_muted(key)),
        C::ResetTitle => act(ui, |s| {
            s.core.store(key.private).set_tab_custom_title(key.id, "").ok();
            s.model.reload_space(&s.core);
        }),
        C::MoveToSpace(ix) => act(ui, |s| {
            s.move_tab(key, ix);
        }),
        C::AddToGroup(id) => act(ui, |s| {
            bar::set_group(&mut s.model, &s.core, key, Some(id));
        }),
        C::NewGroup => act(ui, |s| {
            bar::new_group(&mut s.model, &s.core, Some(key));
        }),
        C::RemoveFromGroup => act(ui, |s| {
            bar::set_group(&mut s.model, &s.core, key, None);
        }),
        C::Unload => act(ui, |s| s.unload_tab(key)),
        C::Close => act(ui, |s| s.close_or_unload(key)),
        C::CloseOthers => act(ui, |s| s.close_many(&bar::other_unpinned(&s.model, key))),
        C::CloseBelow => act(ui, |s| s.close_many(&bar::tabs_below(&s.model, key))),
        C::ReturnToPinned => act(ui, |s| s.return_to_pinned(key)),
        C::SetPinnedUrl => act(ui, |s| s.set_pinned_url(key)),
        C::Bookmark => super::super::bookmarks::bookmark_tab(ui, Some(key)),
        C::SwitchEngine | C::RotateSplit | C::CloseSplit | C::Sleep | C::SleepOthers => {}
    }
}

fn change_icon(bar: Bar, target: Target) -> AnyElement {
    item(bar, "Change Icon…", true, move |_| open_menu(bar, target, Point::new(Points(0.), Points(Theme::tab_row()))))
}

fn stored_icon(ui: Ui, target: Target) -> String {
    ui.read(|s| match target {
        Target::FolderIcon(id) => s.model.folders.iter().find(|f| f.id == id).map(|f| f.icon.clone()),
        Target::GroupIcon(id) => s.model.groups.iter().find(|g| g.id == id).map(|g| g.icon.clone()),
        _ => None,
    })
    .unwrap_or_default()
}

fn set_icon(bar: Bar, target: Target, icon: &str) {
    bar.menu.set(None);
    act(bar.ui, |s| {
        let store = s.core.store(s.model.private());
        let saved = match target {
            Target::FolderIcon(id) => browser_core::icon::set_folder(store, id, icon),
            Target::GroupIcon(id) => browser_core::icon::set_group(store, id, icon),
            _ => return,
        };
        match saved {
            Ok(()) => {
                s.model.reload_space(&s.core);
            }
            Err(_) => s.toast_as(browser_core::toast::Tone::Warning, "Use one emoji or a listed symbol".to_owned()),
        }
    });
}

fn icon_picker(bar: Bar, target: Target) -> View {
    let current = stored_icon(bar.ui, target);
    let symbols = browser_core::icon::SYMBOLS.iter().filter_map(|name| {
        let glyph = glyphs::named(name)?;
        let chosen = current == *name;
        Some(
            button()
                .accessibility_label(*name)
                .selected(chosen)
                .on_press(move || set_icon(bar, target, name))
                .w(px(BUTTON))
                .h(px(BUTTON))
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_row()))
                .text_color(Theme::muted)
                .bg(if chosen { Theme::selected() } else { Theme::clear() })
                .smooth()
                .hover(|s| s.bg(Theme::hover()))
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
                .child(glyphs::icon(glyph, 14.))
                .into_element(),
        )
    });
    let emoji = signal(browser_core::icon::emoji(&current).to_owned());
    let field = input()
        .label("Emoji")
        .placeholder("Emoji")
        .placeholder_color(Theme::faint)
        .auto_correct(false)
        .value(move || emoji.get())
        .on_change(move |v: &str| emoji.set(v.to_owned()))
        .on_submit(move |v: &str| set_icon(bar, target, v.trim()))
        .flex_1()
        .min_w(px(0.))
        .h(px(BUTTON))
        .px_2()
        .rounded(px(Theme::radius_row()))
        .bg(Theme::control)
        .text_size(px(TEXT));
    view().flex_col().gap_1().child(view().flex_row().flex_wrap().children(symbols)).child(
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .child(field)
            .child((!current.is_empty()).then(|| menu_item("Remove", true, move || set_icon(bar, target, "")).flex_none())),
    )
}

fn folder_items(bar: Bar, id: Id) -> Vec<AnyElement> {
    vec![
        change_icon(bar, Target::FolderIcon(id)),
        item(bar, "New Subfolder", true, move |ui| {
            act(ui, |s| {
                bar::new_folder(&mut s.model, &s.core, Some(id));
            })
        }),
        menu_separator().into_element(),
    ]
    .into_iter()
    .chain(live_items(bar, id))
    .chain([item(bar, "Delete Folder…", true, move |ui| {
        let delete = move || act(ui, |s| delete_folder(s, id));
        if ui.read(|s| s.model.folder_contents(id).0.is_empty()) {
            delete();
        } else {
            panels::confirm("Delete this folder?", "Its tabs and subfolders are deleted too.", "Delete", delete);
        }
    })])
    .collect()
}

/// Open Source to Refresh and Stop Updating for a live folder, or Make Live Folder…; nothing in a private space.
fn live_items(bar: Bar, id: Id) -> Vec<AnyElement> {
    use browser_core::live_folder::{self, MAKE_LIVE, OPEN_SOURCE, STOP};
    let (offered, source) = bar.ui.read(|s| (live_folder::offered(&s.model), live_folder::source_of(&s.model, id)));
    let entries = match source {
        Some(source) => vec![
            item(bar, OPEN_SOURCE, true, move |ui| {
                act(ui, |s| {
                    s.new_tab(Some(source.url().as_str()));
                });
                ui.show(Screen::Browse);
            }),
            item(bar, STOP, true, move |ui| {
                act(ui, |s| {
                    live_folder::stop(&mut s.model, &s.core, id);
                })
            }),
        ],
        None if offered => vec![item(bar, MAKE_LIVE, true, move |_| open_menu(bar, Target::LiveSource(id), Point::new(Points(0.), Points(Theme::tab_row()))))],
        None => return Vec::new(),
    };
    entries.into_iter().chain([menu_separator().into_element()]).collect()
}

fn live_source_field(bar: Bar, id: Id) -> View {
    let typed = signal(String::new());
    let make = move |v: &str| {
        bar.menu.set(None);
        let v = v.to_owned();
        act(bar.ui, |s| {
            if !browser_core::live_folder::make_live(&mut s.model, &s.core, id, &v) {
                s.toast_as(browser_core::toast::Tone::Warning, browser_core::live_folder::REFUSED.to_owned());
            }
        });
    };
    let field = input()
        .label(browser_core::live_folder::PROMPT)
        .placeholder(browser_core::live_folder::PROMPT)
        .placeholder_color(Theme::faint)
        .auto_correct(false)
        .value(move || typed.get())
        .on_change(move |v: &str| typed.set(v.to_owned()))
        .on_submit(make)
        .flex_1()
        .min_w(px(240.))
        .h(px(BUTTON))
        .px_2()
        .rounded(px(Theme::radius_row()))
        .bg(Theme::control)
        .text_size(px(TEXT));
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(field)
        .child(menu_item(browser_core::live_folder::MAKE_LIVE.trim_end_matches('…'), true, move || make(&typed.get_untracked())).flex_none())
}

fn group_items(bar: Bar, id: Id) -> Vec<AnyElement> {
    vec![
        change_icon(bar, Target::GroupIcon(id)),
        item(bar, "New Tab in Group", true, move |ui| {
            act(ui, |s| {
                if let Some(key) = s.new_tab(None) {
                    bar::set_group(&mut s.model, &s.core, key, Some(id));
                }
            });
            ui.show(Screen::Browse);
        }),
        menu_separator().into_element(),
        item(bar, "Ungroup", true, move |ui| {
            act(ui, |s| {
                bar::remove_group(&mut s.model, &s.core, id, true);
            })
        }),
        menu_separator().into_element(),
        item(bar, "Close Group", true, move |ui| close_group(ui, id)),
    ]
}

fn organize_items(bar: Bar) -> Vec<AnyElement> {
    let (cleanable, assistant) = bar.ui.read(|s| (bar::cleanable(&s.model), s.model.assistant_offered(&s.core, None)));
    bar::organize(cleanable, assistant)
        .into_iter()
        .map(|(label, o)| {
            item(bar, label, true, move |ui| match o {
                bar::Organize::NewGroup => act(ui, |s| {
                    let active = s.model.active;
                    bar::new_group(&mut s.model, &s.core, active);
                }),
                bar::Organize::NewFolder => act(ui, |s| {
                    bar::new_folder(&mut s.model, &s.core, None);
                }),
                bar::Organize::CleanUp => {
                    tarn_nsh_shared::motion::resort();
                    act(ui, |s| s.clean_up());
                }
                bar::Organize::GroupWithAssistant => super::super::assistant::group_tabs(ui),
            })
        })
        .collect()
}

fn space_items(bar: Bar) -> Vec<AnyElement> {
    let (ix, private) = bar.ui.read(|s| (s.model.space_ix, s.model.current_space().is_none_or(|c| c.private)));
    // The switcher at the sidebar's bottom edge lists the spaces to go to first.
    let spaces: Vec<_> =
        bar.ui.read(|s| s.spaces().into_iter().filter(|i| s.model.space_shown(i.ix)).map(|i| (i.ix, i.name, i.ix == s.model.space_ix)).collect());
    let listed = !spaces.is_empty();
    spaces
        .into_iter()
        .map(|(to, name, current)| {
            menu_check(name, current, move || {
                bar.menu.set(None);
                bar.ui.choose_space(to);
            })
            .into_element()
        })
        .chain(listed.then(|| menu_separator().into_element()))
        .chain([
            item(bar, "Edit Space…", !private, move |ui| ui.show(Screen::SpaceEdit(ix))),
            item(bar, "New Space…", bar.ui.read(|s| s.can_add_space()), |ui| ui.show(Screen::SpaceNew)),
            item(bar, "Share Space…", !private, move |ui| crate::ui::space_share::share(ui, ix)),
            item(bar, "Import Space…", !private && bar.ui.read(|s| s.can_add_space()), crate::ui::space_share::import),
        ])
        .collect()
}

pub(super) fn open_settings(ui: Ui, pane: Pane) {
    ui.settings_pane.set(pane);
    ui.show(Screen::Settings);
}

/// The profile switcher: every profile with its colour, then Manage Profiles; a private space's
/// profile lives in the private store, so it is not edited from here.
fn profile_items(bar: Bar) -> Vec<AnyElement> {
    let ui = bar.ui;
    let (current, profiles) = ui.read(|s| (s.model.current_space().filter(|c| !c.private).map(|c| c.space.profile_id), s.profiles()));
    let mut items: Vec<AnyElement> = profiles
        .into_iter()
        .filter(|p| !p.is_private)
        .map(|p| {
            let id = p.id;
            let dot = view().w(px(10.)).h(px(10.)).flex_none().rounded_full().bg(Theme::profile_color(&p.color).unwrap_or_else(Theme::muted));
            menu_check(browser_core::text::bounded_title(&p.name), current == Some(id), move || {
                bar.menu.set(None);
                if let Some(space) = ui.read(|s| s.profile_space(id)) {
                    ui.choose_space(space);
                }
            })
            .child(dot)
            .into_element()
        })
        .collect();
    items.push(item(bar, "Manage Profiles…", true, |ui| open_settings(ui, Pane::Profile)));
    items.push(menu_separator().into_element());
    items.push(item(bar, "Settings…", true, |ui| open_settings(ui, Pane::Appearance)));
    items.push(item(bar, "Show Library", true, |ui| ui.show(Screen::History)));
    if let Some(id) = current {
        items.push(item(bar, "Edit Profile…", true, move |ui| ui.show(Screen::ProfileEdit(id))));
    }
    items.push(item(bar, "New Space…", ui.read(|s| s.can_add_space()), |ui| ui.show(Screen::SpaceNew)));
    items
}

fn delete_folder(s: &mut AppShell, id: Id) {
    let (keys, _) = s.model.folder_contents(id);
    let active = s.model.active.is_some_and(|a| keys.contains(&a));
    if !bar::delete_folder(&mut s.model, &s.core, id) {
        return;
    }
    for key in &keys {
        s.forget(*key);
    }
    if active {
        s.model.active = None;
        match s.model.pick(|k| keys.contains(&k)) {
            Some(next) => s.activate(next),
            None => {
                s.new_tab(None);
            }
        }
    }
}

fn close_group(ui: Ui, id: Id) {
    act(ui, |s| s.close_group(id));
}

fn pressable_view() -> View {
    view().accessible(true).role(AccessibilityRole::Button)
}

fn press(bar: Bar, target: Target) {
    let ui = bar.ui;
    match target {
        Target::Tab(key) => activate(ui, key),
        Target::Folder(id) => act(ui, |s| s.model.toggle_folder(id)),
        Target::Group(id) => act(ui, |s| {
            s.model.toggle_group(&s.core, id);
        }),
        Target::Space
        | Target::Organize
        | Target::FolderIcon(_)
        | Target::GroupIcon(_)
        | Target::LiveSource(_)
        | Target::Chats
        | Target::Bookmarks
        | Target::Bookmark(_)
        | Target::Profile => {}
    }
}

fn with_menu(bar: Bar, target: Target, element: View) -> View {
    let pointer = signal(false);
    element
        .relative()
        .on_mouse_enter(move |_: &MouseEvent| pointer.set(true))
        .on_mouse_leave(move |_: &MouseEvent| pointer.set(false))
        .on_context_menu(move |e: &ContextMenuEvent| open_menu(bar, target, e.position))
        .on_long_press(move |e: &PressEvent| {
            if pointer.get_untracked() {
                press(bar, target)
            } else {
                tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
                open_menu(bar, target, e.position)
            }
        })
        .child(menu_anchor(bar, target))
}

fn state_glyph(bar: Bar, key: TabKey, busy: impl Fn() -> bool + 'static) -> AnyElement {
    let ui = bar.ui;
    let look = bar.look.get_untracked();
    let state = computed(move || {
        ui.read(|s| {
            let asleep = asleep(s, key);
            let playing = !asleep && s.player.shown(&[]).is_some_and(|(k, m)| k == key && m.playing);
            match (asleep && look.dim, playing, s.model.tab(key).map(|t| t.kind)) {
                _ if busy() => None,
                (true, ..) => Some((glyphs::MOON, "Asleep")),
                (false, true, _) => Some((glyphs::VOLUME_2, "Playing")),
                (false, false, Some(TabKind::Pinned)) if !look.cards => Some((glyphs::PIN, "Pinned")),
                _ => None,
            }
        })
    });
    dynamic(move || {
        state.get().map(|(glyph, name)| {
            view().w(px(CLOSE_WIDTH)).flex_none().items_center().text_color(Theme::faint).accessible(true).label(name).child(glyphs::icon(glyph, STATE_GLYPH))
        })
    })
}

fn tab_row(bar: Bar, key: TabKey, depth: usize, track: Option<motion::Track>) -> View {
    let ui = bar.ui;
    let hovered = signal(false);
    let active = move || ui.read(|s| s.model.active == Some(key));
    let closable = move || ui.read(|s| s.model.tab(key).is_some_and(|t| t.kind != TabKind::Tile));
    let under = move || hovered.get() || bar.slid.get() == Some(key);
    let shown = move || closable() && (under() || active());
    let title = move || noted_title(ui, key);
    let split = move || ui.read(|s| (s.splits.contains(key) && s.model.active != Some(key)).then(|| s.shown_split().is_some_and(|p| p.panes().contains(&key))));
    let close = view()
        .flex_none()
        .overflow_hidden()
        .w(move || px(CLOSE_WIDTH * f32::from(u8::from(shown()))))
        .ml(move || px(-CLOSE_GAP * f32::from(u8::from(!shown()))))
        .opacity(move || f32::from(u8::from(shown())))
        .child(dynamic(move || match ui.read(|s| s.return_url(key)).and_then(|u| u.host_str().map(browser_core::text::bounded_title)) {
            Some(host) => glyph_button(glyphs::MINUS, &format!("Return to {host}"), Placement::Top, move || act(ui, |s| s.return_to_pinned(key))),
            None => glyph_button(glyphs::CLOSE, "Close Tab", Placement::Top, move || {
                bar.slid.set(if hovered.get_untracked() || bar.slid.get_untracked() == Some(key) {
                    bar.layout.with_untracked(|l| bar::slides_under(l, key))
                } else {
                    None
                });
                tarn_nsh_shared::motion::animate_next(tarn_nsh_shared::motion::POP);
                act(ui, |s| s.close_or_unload(key))
            }),
        }));
    let sweep = if ui.arrived.take(key.id) { spring_in(MotionChannel::TranslateX, -SWEEP) } else { motion() };
    let row = pressable_view()
        .test_id("tab")
        .label(title)
        .on_press(move |e: &PressEvent| {
            press(bar, Target::Tab(key));
            if e.clicks == 2 && renamable(ui, key) {
                bar.renaming.set(Some(key));
            }
        })
        .relative()
        .flex_row()
        .items_center()
        .h(move || px(Theme::tab_row()))
        .pl(px(ROW_INSET + indent(bar, depth)))
        .pr(px(2.))
        .gap(px(CLOSE_GAP))
        .rounded(px(Theme::radius_row()))
        .bg(move || if under() && !active() && track.is_none() { Theme::hover() } else { Theme::clear() })
        .group()
        .border_1()
        .border_color(Theme::clear)
        .bind_motion(&sweep)
        // Glass behind the row, not around it, so its buttons are not drawn as glass of their own.
        .child(view().absolute().inset_0().rounded(px(Theme::radius_row())).liquid_when(move || active() && track.is_none()))
        .child(motion::highlight(move || active() && Theme::liquid().is_none() && track.is_none(), Theme::selected, Theme::radius_row()))
        // Over the highlight, so a press shows on the selected tab too.
        .child(view().absolute().inset_0().rounded(px(Theme::radius_row())).group_active(|s| s.bg(Theme::pressed())))
        .child(dynamic(move || {
            split().map(|on| {
                view().absolute().left(px(0.)).top(px(9.)).bottom(px(9.)).w(px(3.)).rounded_full().bg(if on { Theme::accent() } else { Theme::faint() })
            })
        }))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).flex_none().items_center().justify_center().child(tab_icon(ui, key, GLYPH, 14.)))
        .child(dynamic(move || {
            ui.read(|s| s.model.burner_shown()).then(|| {
                view()
                    .flex_none()
                    .text_color(Theme::warning)
                    .tooltip(tip("Burner tab: nothing is kept after it closes", Placement::Top))
                    .child(glyphs::icon(glyphs::FLAME, 14.))
            })
        }))
        .child(dynamic(move || {
            if bar.renaming.get() == Some(key) {
                return rename_field(bar, key);
            }
            text(title)
                .text_size(px(TEXT))
                .text_color(move || if ui.read(|s| asleep(s, key)) && !active() { Theme::asleep() } else { Theme::text() })
                .style_when(active, |s| s.font_weight(FontWeight::MEDIUM))
                .flex_1()
                .truncate()
                .into_element()
        }))
        .child(dynamic(move || {
            (bar.look.get_untracked().dots && bar.renaming.get() != Some(key) && ui.read(|s| s.model.unread(key)))
                .then(|| view().w(px(6.)).h(px(6.)).flex_none().rounded_full().bg(Theme::muted).accessible(true).label("Changed since you last looked"))
        }))
        .child(when(
            move || ui.read(|s| s.tab_muted(key)),
            move || view().text_color(Theme::muted).accessible(true).label("Site muted").child(glyphs::icon(glyphs::VOLUME_X, 12.)),
        ))
        .child(state_glyph(bar, key, shown))
        .child(when(closable, move || close.clone()));
    let row =
        draggable(bar, key, with_menu(bar, Target::Tab(key), crate::ui::split::swipe_to_page(ui, key, move || bar.renaming.get_untracked() == Some(key), row)));
    match track {
        Some(track) => track.row(key.id.cast_unsigned(), active, row),
        None => row,
    }
    .on_mouse_enter(move |e: &MouseEvent| {
        bar.slid.set(None);
        hovered.set(true);
        rest_on(ui, key, e.page_position.y.0 - e.position.y.0);
    })
    .on_mouse_leave(move |_: &MouseEvent| {
        if bar.slid.get_untracked() == Some(key) {
            bar.slid.set(None);
        }
        hovered.set(false);
        if ui.rest.with(|r| r.leave(key)) {
            ui.hover_card.set(None);
        }
    })
}

/// The pointer came to rest on `key`'s row, whose top is `y` in the window: its card shows once
/// it has rested `CARD_DELAY` there.
fn rest_on(ui: Ui, key: TabKey, y: f32) {
    if !ui.read_data(|s| s.switch_on(browser_core::prefs::HOVER_CARDS)) {
        return;
    }
    if ui.rest.with(|r| r.enter(key, nsh_core::time::now())) {
        ui.hover_card.set(None);
    }
    set_timeout(browser_core::hover::CARD_DELAY, move || {
        if ui.rest.with(|r| r.due(nsh_core::time::now())).is_some_and(|(k, wait)| k == key && wait.is_zero()) {
            ui.hover_card.set(Some((key, y)));
        }
    });
}

/// Scrolling moves the rows from under the pointer and the card, so the card goes until the
/// pointer rests on a row again.
fn leave_list(ui: Ui) {
    ui.rest.with(|r| *r = browser_core::hover::Rest::default());
    if ui.hover_card.get_untracked().is_some() {
        ui.hover_card.set(None);
    }
}

const CARD_WIDTH: f32 = 240.;
const CARD_GAP: f32 = 8.;
const SHOT_HEIGHT: f32 = 135.;

/// The card beside the sidebar for the tab row the pointer rests on: its title and address, over a
/// still of its page while Tab previews is Page, never for a private space's tab, whose card also
/// goes at once.
pub(super) fn hover_card(ui: Ui) -> AnyElement {
    tarn_nsh_shared::motion::presence_sprung(
        move || ui.hover_card.get().filter(|(key, _)| ui.read(|s| s.model.tab(*key).is_some())),
        |(key, _)| key.private,
        move |card| {
            let key = card.get_untracked().0;
            let page = !key.private && ui.read_data(|s| s.switch_on(browser_core::prefs::PAGE_PREVIEWS));
            let lines = move || {
                ui.read(|s| {
                    let (place, state) = browser_core::hover::card_lines(&s.tab_url(key), asleep(s, key), false);
                    (s.tab_title(key), if state.is_empty() { place } else { format!("{place} \u{b7} {state}") })
                })
            };
            let top = move || {
                let tall = if page { SHOT_HEIGHT + 60. } else { 56. };
                (card.get().1).min(window().height.0 - tall - CARD_GAP).max(CARD_GAP)
            };
            view()
                .absolute()
                .left(px(WIDTH + MARGIN + CARD_GAP))
                .top(move || px(top()))
                .w(px(CARD_WIDTH))
                .pointer_events(PointerEvents::None)
                .test_id("hover-card")
                .px_3()
                .py_2()
                .flex_col()
                .gap_1()
                .rounded(px(Theme::radius_panel()))
                .bg(Theme::panel)
                .border_1()
                .border_color(Theme::surface_edge)
                .shadow(Theme::elevation(10., 30.))
                .child(page.then(|| {
                    view()
                        .h(px(SHOT_HEIGHT))
                        .mb_1()
                        .rounded(px(Theme::radius_row()))
                        .overflow_hidden()
                        .bg(Theme::hover)
                        .child(super::super::gesture::top_of_face(ui, key))
                }))
                .child(text(move || SharedString::from(lines().0)).text_size(px(TEXT)).font_weight(FontWeight::MEDIUM).truncate())
                .child(text(move || SharedString::from(lines().1)).text_size(px(TEXT_SMALL)).text_color(Theme::muted).truncate())
        },
    )
}

/// `key`'s title, noted for the ghost its row leaves when the tab closes.
fn noted_title(ui: Ui, key: TabKey) -> SharedString {
    let title = ui.read(|s| s.tab_title(key));
    ui.on_screen.with(|o| o.faces.entry(key).or_default().title.clone_from(&title));
    SharedString::from(title)
}

fn renamable(ui: Ui, key: TabKey) -> bool {
    ui.read(|s| s.model.tab(key).is_some_and(|t| t.kind != TabKind::Tile))
}

fn spot(bar: Bar, at: Spot, element: View) -> View {
    let handle = element_ref();
    bar.spots.with(|m| m.insert(at, handle));
    cleanup(move || {
        bar.spots.try_with(|m| {
            if m.get(&at) == Some(&handle) {
                m.remove(&at);
            }
        });
    });
    element.element_ref(&handle)
}

fn drop_at(s: &AppShell, at: Spot) -> Option<DropAt> {
    match at {
        Spot::Tab(key) => DropAt::before(&s.model, key),
        Spot::Folder(id) => Some(DropAt::zone(TabKind::Pinned, Some(id), None)),
        Spot::Group(id) => Some(DropAt::zone(TabKind::Ephemeral, None, Some(id))),
        Spot::Tiles => Some(DropAt::zone(TabKind::Tile, None, None)),
        Spot::Pinned => Some(DropAt::zone(TabKind::Pinned, None, None)),
        Spot::Loose => Some(DropAt::zone(TabKind::Ephemeral, None, None)),
    }
}

fn land(bar: Bar, key: TabKey, by: Point<Points>) {
    let ui = bar.ui;
    let Some(row) = bar.spots.with(|m| m.get(&Spot::Tab(key)).copied()) else { return };
    let spots: Vec<(Spot, ElementRef)> = bar.spots.with(|m| m.iter().map(|(k, v)| (*k, *v)).collect());
    drop(spawn(async move {
        let Some(row) = row.measure().await else { return };
        let at = Point::new(row.page.x + row.frame.size.width / 2. + by.x, row.page.y + row.frame.size.height / 2. + by.y);
        let mut best: Option<(f32, Spot)> = None;
        for (spot, handle) in spots {
            let Some(m) = handle.measure().await else { continue };
            let (w, h) = (m.frame.size.width, m.frame.size.height);
            let inside = at.x >= m.page.x && at.x <= m.page.x + w && at.y >= m.page.y && at.y <= m.page.y + h;
            if inside && best.is_none_or(|(area, _)| w.0 * h.0 < area) {
                best = Some((w.0 * h.0, spot));
            }
        }
        if let Some((_, spot)) = best {
            act(ui, |s| {
                if let Some(at) = drop_at(s, spot) {
                    bar::drop_tab(&mut s.model, &s.core, key, at);
                }
            });
        }
    }));
}

fn draggable(bar: Bar, key: TabKey, element: View) -> View {
    let lift = animated_value(0.);
    cleanup(move || {
        if bar.dragged.try_get() == Some(Some(key)) {
            bar.dragged.try_set(None);
        }
    });
    spot(bar, Spot::Tab(key), element)
        .pan_values(None, Some(&lift))
        .bind_translate_y(&lift)
        .pan_enabled(move || bar.pointer.get() && bar.renaming.get() != Some(key))
        .on_pan_start(move |_: &PanEvent| bar.dragged.set(Some(key)))
        .on_pan_end(move |e: &PanEvent| {
            bar.dragged.set(None);
            lift.set(0.);
            if !e.cancelled {
                land(bar, key, e.translation);
            }
        })
        .on_mouse_enter(move |_: &MouseEvent| bar.pointer.set(true))
}

fn rename_field(bar: Bar, key: TabKey) -> AnyElement {
    let ui = bar.ui;
    let start = ui.read(|s| s.tab_title(key));
    let typed = stored(start.clone());
    let start_name = stored(start.clone());
    let done = move |commit: bool| {
        if bar.renaming.get_untracked() != Some(key) {
            return;
        }
        let name = typed.get();
        let changed = name != start_name.get();
        bar.renaming.set(None);
        if commit && changed {
            act(ui, |s| {
                let page = s.page_shown_title(key);
                bar::rename_tab(&mut s.model, &s.core, key, &name, &page);
            });
        }
    };
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| done(false));
    let all = start.encode_utf16().count() as u32;
    input()
        .default_value(start)
        .selected_range((0, all))
        .auto_focus(true)
        .label("Name")
        .on_change(move |v: &str| {
            typed.replace(v.to_owned());
        })
        .on_submit(move |v: &str| {
            typed.replace(v.to_owned());
            done(true);
        })
        .on_blur(move || done(true))
        .flex_1()
        .min_w(px(0.))
        .h(move || px(Theme::tab_row() - 8.))
        .px_1()
        .rounded(px(Theme::radius_small()))
        .bg(Theme::raised)
        .text_size(px(TEXT))
        .text_color(Theme::text)
        .into_element()
}

/// In a card a top folder's rows sit flush, so each level steps in one less.
fn indent(bar: Bar, depth: usize) -> f32 {
    (if bar.look.get_untracked().cards { depth.saturating_sub(1) } else { depth }) as f32 * INDENT
}

fn summary_row(ui: Ui, (urls, count): (Vec<String>, usize)) -> View {
    let icons = ui.read(|s| urls.iter().map(|u| (s.site_icon(u), host(u))).collect::<Vec<_>>());
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .children(icons.into_iter().map(|(icon, host)| site_tile(icon, &host, 14.).into_element()))
        .child((count > 0).then(|| text(count.to_string()).text_size(px(TEXT_SMALL)).text_color(Theme::muted).pl_1().pr(px(6.))))
}

fn row(bar: Bar, r: &Row, track: Option<motion::Track>) -> View {
    match &r.kind {
        RowKind::Tab(key) => tab_row(bar, *key, r.depth, track),
        RowKind::Split(panes) => view()
            .flex_row()
            .gap(move || px(Theme::row_gap()))
            .pl(px(indent(bar, r.depth)))
            .children(panes.iter().map(|k| view().flex_1().min_w(px(0.)).child(tab_row(bar, *k, 0, None)))),
        RowKind::Folder(id) => folder_row(bar, *id, r.depth),
    }
}

fn folder_row(bar: Bar, id: Id, depth: usize) -> View {
    let ui = bar.ui;
    let card = bar.look.get_untracked().cards && depth == 0;
    let icon = computed(move || ui.read(|s| s.model.folders.iter().find(|f| f.id == id).map(|f| f.icon.clone()).unwrap_or_default()));
    let name = move || ui.read(|s| s.model.folders.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_default());
    let open = move || ui.read(|s| s.model.expanded.contains(&id));
    let header = pressable_view()
        .label(move || SharedString::from(name()))
        .on_press(move || press(bar, Target::Folder(id)))
        .flex_row()
        .items_center()
        .h(move || px(Theme::tab_row() - if card { 2. } else { 0. }))
        .pl(px(if card { 6. } else { ROW_INSET + indent(bar, depth) }))
        .pr(px(if card { 2. } else { ROW_INSET }))
        .gap(px(if card { 8. } else { CLOSE_GAP }))
        .rounded(px(Theme::radius_row()))
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).items_center().justify_center().text_color(if card { Theme::muted } else { Theme::space_label }).child(
            dynamic(move || {
                let plain = if card && open() { glyphs::FOLDER_OPEN } else { glyphs::FOLDER };
                chosen_icon(&icon.get(), 14.).unwrap_or_else(|| glyphs::icon(plain, 14.).into_element())
            }),
        ))
        .child(text(name).text_size(px(TEXT)).font_weight(if card { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD }).text_color(Theme::text).truncate())
        .child(view().text_color(Theme::muted).child(tarn_nsh_shared::motion::chevron(open, 12.)))
        .child(view().flex_1())
        .child(dynamic(move || {
            (card && !open()).then(|| summary_row(ui, ui.read(|s| bar::folder_summary(&s.model, &browser_core::tabs::folder_tree(&s.model.folders, id)))))
        }));
    spot(
        bar,
        Spot::Folder(id),
        with_menu(bar, Target::Folder(id), header).child(menu_anchor(bar, Target::FolderIcon(id))).child(menu_anchor(bar, Target::LiveSource(id))),
    )
}

fn pinned_block(bar: Bar, block: Vec<Row>) -> View {
    let ui = bar.ui;
    let list = view().flex_col().gap(move || px(Theme::row_gap())).children(block.iter().map(|r| row(bar, r, None)));
    let Some(RowKind::Folder(id)) = block.first().map(|r| r.kind.clone()) else { return list };
    let open = move || ui.read(|s| s.model.expanded.contains(&id));
    if bar.look.get_untracked().cards {
        let empty =
            move || open() && ui.read(|s| !s.model.tabs.iter().any(|t| t.folder_id == Some(id)) && !s.model.folders.iter().any(|f| f.parent_id == Some(id)));
        let hint = move || {
            view()
                .h(move || px(Theme::tab_row()))
                .pl(px(ROW_INSET))
                .justify_center()
                .child(text("Drag tabs here").text_size(px(TEXT_SMALL)).text_color(Theme::faint))
        };
        let card = view()
            .my(px(2.))
            .p(px(INNER_PAD))
            .rounded(px(Theme::radius_tile()))
            .bg(Theme::group)
            .child(list)
            .child(when(move || empty() && bar.pointer.get(), hint));
        // Registered after its header, so the whole card, "Drag tabs here" included, takes the drop.
        return spot(bar, Spot::Folder(id), card);
    }
    view()
        .relative()
        .my(move || px(if open() { 4. } else { 0. }))
        .p(move || px(if open() { INNER_PAD } else { 0. }))
        .child(when(open, || view().absolute().inset_0().rounded(px(Theme::radius_tile())).bg(Theme::group)))
        .child(list)
}

fn pinned(bar: Bar) -> View {
    let area = view().flex_col().gap(move || px(Theme::row_gap())).mt_1().min_h(px(12.)).rounded(px(Theme::radius_row())).child(each(
        move || bar.layout.with(|l| l.pinned.clone()),
        |b: &Vec<Row>| b.clone(),
        move |b, _| pinned_block(bar, b.get_untracked()),
    ));
    spot(bar, Spot::Pinned, area)
}

fn tiles(bar: Bar) -> View {
    let ui = bar.ui;
    let look = bar.look.get_untracked();
    let (_, side) = tile_grid(WIDTH);
    let (side, glyph, min) = (look.tiles.height(side), look.tiles.glyph(), look.tiles.min_width());
    let radius = if look.tiles == TileShape::Compact { Theme::radius_row() } else { Theme::radius_tile() };
    let count = computed(move || bar.layout.with(|l| l.tiles.len()));
    let width = move || browser_core::tabs::tile_row_sized(WIDTH - 2. - 2. * TILE_GAP, TILE_SPACING, count.get(), min).1;
    let grid = view().flex_row().flex_wrap().gap(px(TILE_SPACING)).child(each(
        move || bar.layout.with(|l| l.tiles.clone()),
        |k: &TabKey| *k,
        move |key, _| {
            let key = key.get_untracked();
            let active = move || ui.read(|s| s.model.active == Some(key));
            let split = move || ui.read(|s| (s.splits.contains(key), s.shown_split().is_some_and(|p| p.panes().contains(&key))));
            let tile = pressable_view()
                .label(move || SharedString::from(ui.read(|s| s.tab_title(key))))
                .on_press(move || press(bar, Target::Tab(key)))
                .w(move || px(width()))
                .h(px(side))
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .style_with(move |s| if Theme::liquid().is_some() { s.bg(Theme::clear()) } else { tarn_nsh_shared::sidebar::tile_depth(s, active()) })
                .child(backdrop(radius, move || if active() { Theme::lifted() } else { Theme::surface() }))
                .smooth()
                .hover(move |s| if active() { s } else { s.bg(Theme::hover()) })
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
                .border_1()
                .border_color(move || match (active(), split()) {
                    (false, (_, true)) => Theme::accent(),
                    (false, (true, false)) => Theme::faint(),
                    _ => Theme::clear(),
                })
                .bind_motion(&if ui.arrived.take(key.id) { spring_in(MotionChannel::TranslateY, motion::TILE_RISE) } else { motion() })
                .child(tab_icon(ui, key, glyph, 18.));
            draggable(bar, key, with_menu(bar, Target::Tab(key), crate::ui::split::swipe_to_page(ui, key, || false, tile)))
        },
    ));
    spot(bar, Spot::Tiles, grid)
}

fn new_tab_row(bar: Bar) -> View {
    let ui = bar.ui;
    let new = button()
        .accessibility_label("New Tab")
        .on_press(move || {
            tarn_nsh_shared::motion::animate_next(tarn_nsh_shared::motion::POP);
            bars::open_new_tab(ui)
        })
        .flex_1()
        .flex_row()
        .items_center()
        .h(move || px(Theme::tab_row()))
        .pl(px(ROW_INSET))
        .gap(px(CLOSE_GAP))
        .rounded(px(Theme::radius_row()))
        .text_color(Theme::muted)
        .smooth()
        .hover(|s| s.bg(Theme::hover()).text_color(Theme::text()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).flex_none().items_center().justify_center().child(glyphs::icon(glyphs::PLUS, 14.)))
        .child(text("New tab").text_size(px(TEXT)).flex_1());
    view().flex_col().child(view().flex_row().items_center().pr(px(2.)).child(new))
}

fn open_chat(ui: Ui, id: Option<Id>) {
    let host = super::super::assistant::Host(ui);
    match id {
        Some(id) if !ui.chat.restore(host, id) => return,
        Some(_) => {}
        None => {
            ui.chat.finish(host);
            ui.chat.close();
        }
    }
    super::super::assistant::open(ui, false);
}

/// The profile's latest assistant chats under a header that folds them and starts a new one.
fn chats(bar: Bar) -> AnyElement {
    let ui = bar.ui;
    // Read again when the profile or its chats change; the minute only counts when something else redraws.
    let key = computed(move || ui.read(|s| (s.chat_profile(), s.core.disk.chat_changes(), browser_core::now() / 60_000)));
    let listed = computed(move || {
        let (profile, ..) = key.get();
        profile.map(|p| untracked(|| ui.read(|s| bar::chat_rows(&s.core.disk, p, browser_core::now()))))
    });
    dynamic(move || {
        let listed = listed.get()?;
        let open = bar.chats_open.get();
        let shown = (ui.screen.get() == Screen::Assistant).then(|| ui.chat.saved()).flatten();
        let header = pressable_view()
            .label("Chats")
            .on_press(move || bar.chats_open.update(|o| *o = !*o))
            .flex_row()
            .items_center()
            .gap_1()
            .h(move || px(Theme::tab_row()))
            .pl(px(ROW_INSET))
            .pr(px(2.))
            .rounded(px(Theme::radius_row()))
            .smooth()
            .hover(|s| s.bg(Theme::hover()))
            .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
            .child(text("Chats").text_size(px(TEXT)).text_color(Theme::muted))
            .child(view().text_color(Theme::faint).child(glyphs::icon(if open { glyphs::CHEVRON_DOWN } else { glyphs::CHEVRON_RIGHT }, 12.)))
            .child(view().flex_1())
            .child(glyph_button(glyphs::SQUARE_PEN, "New Chat", Placement::Top, move || open_chat(ui, None)));
        let rows = listed.into_iter().filter(|_| open).map(move |row| {
            let id = row.id;
            pressable_view()
                .label(row.title.clone())
                .on_press(move || open_chat(ui, Some(id)))
                .flex_row()
                .items_center()
                .gap(px(CLOSE_GAP))
                .h(move || px(Theme::tab_row()))
                .pl(px(ROW_INSET))
                .pr(px(ROW_INSET))
                .rounded(px(Theme::radius_row()))
                .bg(if shown == Some(id) { Theme::selected() } else { Theme::clear() })
                .smooth()
                .hover(|s| s.bg(Theme::hover()))
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
                .child(
                    view()
                        .w(px(GLYPH))
                        .h(px(GLYPH))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .text_color(Theme::muted)
                        .child(glyphs::icon(glyphs::MESSAGE_CIRCLE, 14.)),
                )
                .child(text(row.title).text_size(px(TEXT)).text_color(Theme::text).flex_1().truncate())
                .child(text(row.when).text_size(px(TEXT_SMALL)).text_color(Theme::faint))
                .into_element()
        });
        Some(view().flex_col().gap(move || px(Theme::row_gap())).mt_1().child(with_menu(bar, Target::Chats, header)).children(rows.collect::<Vec<_>>()))
    })
}

/// The profile's bookmarks under a folded header; folders open in place and a page opens in a tab.
fn bookmarks(bar: Bar) -> AnyElement {
    let ui = bar.ui;
    let key = computed(move || ui.read(|s| (s.model.profile(), s.bookmarks_signature())));
    let marks = computed(move || {
        key.get();
        untracked(|| ui.read(|s| s.bookmarks()))
    });
    dynamic(move || {
        let marks = marks.get();
        if marks.is_empty() {
            return None;
        }
        let open = bar.bookmarks_open.get();
        let (profile, _) = key.get();
        let rows = if open { bar.folders.with(|f| browser_core::bookmarks::sidebar_rows(&marks, f.shown(profile))) } else { Vec::new() };
        let header = pressable_view()
            .label("Bookmarks")
            .on_press(move || bar.bookmarks_open.update(|o| *o = !*o))
            .flex_row()
            .items_center()
            .gap_1()
            .h(move || px(Theme::tab_row()))
            .pl(px(ROW_INSET))
            .pr(px(2.))
            .rounded(px(Theme::radius_row()))
            .smooth()
            .hover(|s| s.bg(Theme::hover()))
            .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
            .child(text("Bookmarks").text_size(px(TEXT)).text_color(Theme::muted))
            .child(view().text_color(Theme::faint).child(glyphs::icon(if open { glyphs::CHEVRON_DOWN } else { glyphs::CHEVRON_RIGHT }, 12.)))
            .child(view().flex_1())
            .child(glyph_button(glyphs::LIBRARY, "Manage Bookmarks", Placement::Top, move || ui.show(Screen::Bookmarks(None))));
        let header_at = element_ref();
        let below = browser_core::bookmarks::children_below(&rows);
        let mut open_folders: Vec<(usize, Id)> = Vec::new();
        let mut spots = Vec::new();
        let rows: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, row)| {
                let at = element_ref();
                if let SidebarRow::Mark { bookmark, depth, .. } = &row {
                    open_folders.retain(|(d, _)| d < depth);
                    let inside = open_folders.iter().map(|(_, id)| *id).collect();
                    open_folders.push((*depth, bookmark.id));
                    spots.push(MarkSpot { id: bookmark.id, folder: bookmark.url.is_none(), below: below[ix], inside, at });
                }
                (row, at)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(row, at)| {
                let id = match &row {
                    SidebarRow::Mark { bookmark, .. } => Some(bookmark.id),
                    SidebarRow::More { .. } => None,
                };
                let element = mark_row(bar, profile, row).element_ref(&at);
                match id {
                    Some(id) => with_menu(bar, Target::Bookmark(id), mark_drag(bar, id, at, spots.clone(), header_at, element)).into_element(),
                    None => element.into_element(),
                }
            })
            .collect();
        Some(view().flex_col().gap(move || px(Theme::row_gap())).mt_1().child(with_menu(bar, Target::Bookmarks, header).element_ref(&header_at)).children(rows))
    })
}

fn mark_row(bar: Bar, profile: Option<(bool, Id)>, row: SidebarRow) -> View {
    let ui = bar.ui;
    let (depth, leading, name): (usize, AnyElement, String) = match &row {
        SidebarRow::Mark { bookmark, depth, open } => match &bookmark.url {
            Some(url) => {
                let tile = site_tile(ui.read(|s| s.site_icon(url)), &host(url), GLYPH).into_element();
                (*depth, tile, browser_core::bookmarks::title_or_host(&bookmark.title, url))
            }
            None => {
                let glyph = glyphs::icon(if *open { glyphs::FOLDER_OPEN } else { glyphs::FOLDER }, 14.);
                (*depth, view().text_color(Theme::muted).child(glyph).into_element(), bookmark.title.clone())
            }
        },
        SidebarRow::More { depth, hidden, .. } => {
            (*depth, view().text_color(Theme::faint).child(glyphs::icon(glyphs::LIBRARY, 14.)).into_element(), format!("{hidden} more in the Library"))
        }
    };
    let name = browser_core::text::bounded_title(&name);
    pressable_view()
        .label(name.clone())
        .on_press(move || match &row {
            SidebarRow::Mark { bookmark, .. } => match bookmark.url.clone() {
                Some(url) => {
                    ui.act(|s| s.open_bookmark(&url));
                    ui.show(Screen::Browse);
                }
                None => {
                    let id = bookmark.id;
                    bar.folders.with(|f| {
                        f.shown(profile);
                        f.toggle(id);
                    });
                    bar.bookmarks_open.update(|_| {});
                }
            },
            SidebarRow::More { folder, .. } => ui.show(Screen::Bookmarks(*folder)),
        })
        .flex_row()
        .items_center()
        .gap(px(CLOSE_GAP))
        .h(move || px(Theme::tab_row()))
        .pl(px(ROW_INSET + INDENT * depth as f32))
        .pr(px(ROW_INSET))
        .rounded(px(Theme::radius_row()))
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).flex_none().items_center().justify_center().child(leading))
        .child(text(name).text_size(px(TEXT)).text_color(Theme::text).flex_1().truncate())
}

/// A sidebar bookmark row a dragged one can land on.
#[derive(Clone)]
struct MarkSpot {
    id: Id,
    folder: bool,
    below: bool,
    /// The open folders the row sits in, which a dragged one cannot drop below itself.
    inside: Vec<Id>,
    at: ElementRef,
}

/// A bookmark row dragged with the pointer, as tabs are: it lands above or below another row, into
/// a folder, or on the Bookmarks header at the top of the list.
fn mark_drag(bar: Bar, id: Id, row: ElementRef, spots: Vec<MarkSpot>, header: ElementRef, element: View) -> View {
    let ui = bar.ui;
    let lift = animated_value(0.);
    element
        .pan_values(None, Some(&lift))
        .bind_translate_y(&lift)
        .pan_enabled(move || bar.pointer.get())
        .on_pan_end(move |e: &PanEvent| {
            lift.set(0.);
            if e.cancelled {
                return;
            }
            let (by, spots) = (e.translation, spots.clone());
            drop(spawn(async move {
                let Some(row) = row.measure().await else { return };
                let at = Point::new(row.page.x + row.frame.size.width / 2. + by.x, row.page.y + row.frame.size.height / 2. + by.y);
                let share = |m: &Measurement| {
                    let inside = at.x >= m.page.x && at.x <= m.page.x + m.frame.size.width && at.y >= m.page.y && at.y <= m.page.y + m.frame.size.height;
                    inside.then(|| (at.y.0 - m.page.y.0) / m.frame.size.height.0.max(1.))
                };
                if header.measure().await.as_ref().and_then(share).is_some() {
                    return act(ui, |s| s.bookmark_to_top(id));
                }
                for spot in spots.into_iter().filter(|s| s.id != id && !s.inside.contains(&id)) {
                    if let Some(share) = spot.at.measure().await.as_ref().and_then(share) {
                        let place = browser_core::bookmarks::drop_place(spot.folder, spot.below, share);
                        return act(ui, |s| s.drop_bookmark(id, spot.id, place));
                    }
                }
            }));
        })
        .on_mouse_enter(move |_: &MouseEvent| bar.pointer.set(true))
}

/// A rule across the list, with Tidy, which sorts the loose tabs into groups; its menu has the other ways to organise.
fn tidy(bar: Bar) -> View {
    let ui = bar.ui;
    let tint = move || if ui.read(|s| bar::cleanable(&s.model)) { Theme::muted() } else { Theme::faint() };
    let button = pressable_view()
        .label("Tidy")
        .on_press(move || {
            if ui.read(|s| bar::cleanable(&s.model)) {
                tarn_nsh_shared::motion::resort();
                act(ui, |s| s.clean_up());
            }
        })
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(24.))
        .px(px(6.))
        .rounded(px(Theme::radius_row()))
        .text_color(tint)
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(glyphs::icon(glyphs::BROOM_SPARKLES, 13.))
        .child(text("Tidy").text_size(px(TEXT_SMALL)).text_color(tint));
    view().flex_row().items_center().gap_2().mx_2().my_1().child(view().flex_1().h(px(1.)).bg(Theme::hairline)).child(with_menu(bar, Target::Organize, button))
}

fn group_card(bar: Bar, id: Id) -> View {
    let ui = bar.ui;
    let group = move || {
        ui.read(|s| s.model.groups.iter().find(|g| g.id == id).map(|g| (g.name.clone(), g.color.clone(), g.collapsed, g.icon.clone())).unwrap_or_default())
    };
    let name = move || group().0;
    let cards = bar.look.get_untracked().cards;
    let color = move || group_color(&group().1, id);
    let opening = tarn_nsh_shared::motion::Opening::default();
    let header = pressable_view()
        .label(move || SharedString::from(name()))
        .on_press(move || {
            opening.open();
            press(bar, Target::Group(id));
        })
        .flex_row()
        .items_center()
        .h(move || px(Theme::tab_row() - 2.))
        .pl(px(6.))
        .pr(px(2.))
        .gap_2()
        .rounded(px(Theme::radius_row()))
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(dynamic(move || {
            let (name, tint, collapsed, icon) = group();
            if !cards {
                return group_avatar(&name, &icon, group_color(&tint, id), 18.).into_element();
            }
            let plain = || glyphs::icon(if collapsed { glyphs::FOLDER } else { glyphs::FOLDER_OPEN }, 14.).into_element();
            view()
                .w(px(18.))
                .h(px(18.))
                .flex_none()
                .items_center()
                .justify_center()
                .text_color(color())
                .child(chosen_icon(&icon, 14.).unwrap_or_else(plain))
                .into_element()
        }))
        .child(text(name).text_size(px(TEXT)).font_weight(FontWeight::MEDIUM).text_color(Theme::text).truncate())
        .child(view().text_color(Theme::muted).child(tarn_nsh_shared::motion::chevron(move || !group().2, 12.)))
        .child(view().flex_1())
        .child(dynamic(move || {
            if cards && group().2 {
                return summary_row(ui, ui.read(|s| bar::group_summary(&s.model, id))).into_element();
            }
            glyph_button(glyphs::CLOSE, "Close Group and Its Tabs", Placement::Top, move || close_group(ui, id)).into_element()
        }));
    let tabs = move || bar.layout.with(|l| l.top.iter().chain(&l.groups).find(|(g, _)| *g == id).map(|(_, rows)| rows.clone()).unwrap_or_default());
    let card = view()
        .flex_col()
        .gap(move || px(Theme::row_gap()))
        .my(px(2.))
        .p(px(INNER_PAD))
        .rounded(px(Theme::radius_tile()))
        .smooth()
        .bg(move || if cards && group().2 { Rgba { a: 0.2, ..color() } } else { Theme::group() })
        .map(|v| {
            tarn_nsh_shared::glass::behind(
                v,
                Theme::radius_tile(),
                move || if cards && group().2 { Rgba { a: 0.5, ..color() } } else { Theme::surface() },
                move || cards && group().2,
            )
        })
        .child(with_menu(bar, Target::Group(id), header).child(menu_anchor(bar, Target::GroupIcon(id))))
        .child(when(
            move || !tabs().is_empty(),
            move || {
                let inner = view().flex_col().gap(move || px(Theme::row_gap())).p(px(INNER_PAD)).overflow_hidden().rounded(px(Theme::radius_row() + INNER_PAD));
                let inner = if cards { inner } else { inner.bg(Theme::raised) };
                inner.child(each(
                    tabs,
                    |r: &Row| r.clone(),
                    move |r, ix| view().flex_col().bind_motion(&opening.row(ix.get_untracked())).child(row(bar, &r.get_untracked(), None)).into_element(),
                ))
            },
        ));
    spot(bar, Spot::Group(id), card)
}

/// A loose row that may be leaving, or a spacer standing in for rows not built.
#[derive(Clone, PartialEq)]
enum Slot {
    Row(bool, Ghost<Row>),
    Gap(usize, f32),
}

/// The loose tabs and the group cards. Loose rows away from the part of the list on screen stand
/// as spacers of their height, except those `browser_core::sidebar::kept` keeps.
fn ephemeral(bar: Bar) -> View {
    let ui = bar.ui;
    let (area_top, rows_top) = (signal(None::<f32>), signal(None::<f32>));
    let area = view()
        .flex_col()
        .gap(move || px(Theme::row_gap()))
        .min_h(px(120.))
        .pb(move || px(Theme::tab_row() * 2.))
        .on_layout(move |b: &Bounds<Points>| {
            if area_top.get_untracked() != Some(b.origin.y.0) {
                area_top.set(Some(b.origin.y.0));
            }
        })
        .child(new_tab_row(bar));
    let track = motion::Track::new(false);
    let groups = each(
        move || ui.read(|s| s.model.groups.iter().map(|g| g.id).filter(|id| Some(*id) != s.model.top_group()).collect::<Vec<_>>()),
        |id: &Id| *id,
        move |id, _| group_card(bar, id.get_untracked()),
    );
    let loose = each(
        move || {
            let rows = bar.layout.with(|l| l.loose.clone());
            ui.on_screen.with(|o| {
                o.loose.clone_from(&rows);
                o.prune();
            });
            let rows = ui.leaving.around(&rows.into_iter().map(Ghost::bare).collect::<Vec<_>>());
            let (active, dragged, renaming) = (ui.read(|s| s.model.active), bar.dragged.get(), bar.renaming.get());
            let held = |(gone, g): &(bool, Ghost<Row>)| {
                let keys = match &g.row.kind {
                    RowKind::Tab(key) => std::slice::from_ref(key),
                    RowKind::Split(panes) => panes.as_slice(),
                    RowKind::Folder(_) => &[],
                };
                *gone || keys.iter().any(|&k| [active, dragged, renaming].contains(&Some(k)))
            };
            let keep = |ix: usize| bar::kept(ix, rows.len(), None, held(&rows[ix]));
            let (scrolled, height) = bar.seen.get();
            // A list built again under a scrolled view builds every row until it is placed.
            let near = match (area_top.get(), rows_top.get()) {
                (Some(area), Some(rows)) => bar::near(scrolled - area - rows, height),
                _ if scrolled <= 0. => bar::near(0., 0.),
                _ => f32::NEG_INFINITY..f32::INFINITY,
            };
            let mut gaps = 0;
            bar::spans(&vec![Theme::tab_row(); rows.len()], Theme::row_gap(), near, keep)
                .into_iter()
                .map(|span| match span {
                    bar::Span::Row(ix) => Slot::Row(rows[ix].0, rows[ix].1.clone()),
                    bar::Span::Gap(height) => {
                        gaps += 1;
                        Slot::Gap(gaps, height)
                    }
                })
                .collect::<Vec<_>>()
        },
        |slot: &Slot| match slot {
            Slot::Row(gone, g) => Ok((*gone, g.row.clone())),
            Slot::Gap(n, _) => Err(*n),
        },
        move |item, _| match item.get_untracked() {
            Slot::Gap(..) => view().flex_none().h(move || px(item.with(|s| if let Slot::Gap(_, h) = s { *h } else { 0. }))).into_element(),
            Slot::Row(true, ghost) => leaving_row(&ghost.face, ghost.row.depth, MotionChannel::TranslateX, -SWEEP * 1.5),
            Slot::Row(false, g) => row(bar, &g.row, Some(track)).into_element(),
        },
    );
    let loose =
        track.around(Theme::selected, Theme::hover, Theme::radius_row(), vec![loose.into_element()]).flex_col().gap(move || px(Theme::row_gap())).on_layout(
            move |b: &Bounds<Points>| {
                if rows_top.get_untracked() != Some(b.origin.y.0) {
                    rows_top.set(Some(b.origin.y.0));
                }
            },
        );
    spot(bar, Spot::Loose, area.child(loose).child(groups))
}

/// What a tab's row shows, noted while it is on screen for the ghost it leaves when the tab closes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::ui) struct Face {
    title: String,
    icon: Option<String>,
    host: String,
}

/// A row of the sidebar's loose tabs or of the strip, and what its tab showed.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::ui) struct Ghost<R> {
    row: R,
    face: Face,
}

impl<R> Ghost<R> {
    fn bare(row: R) -> Self {
        Self { row, face: Face::default() }
    }
}

/// The tab rows of the Mac layout as last drawn: the loose rows, the strip's chips and their faces.
#[derive(Default)]
pub(in crate::ui) struct OnScreen {
    loose: Vec<Row>,
    strip: Vec<(TabKey, bool)>,
    faces: HashMap<TabKey, Face>,
}

impl OnScreen {
    /// Keeps the face of every tab still drawn as a loose row or a chip, and no other. A tab can
    /// show in both while tabs on top is switched, so one of them going must not drop its face.
    fn prune(&mut self) {
        let (loose, strip) = (&self.loose, &self.strip);
        self.faces.retain(|key, _| strip.iter().any(|(k, _)| k == key) || loose.iter().any(|r| matches!(r.kind, RowKind::Tab(k) if k == *key)));
    }
}

/// The rows of `rows` whose tabs `gone` lists, with what they showed, where they stood.
fn left<R: Clone>(rows: &[R], tab: impl Fn(&R) -> Option<TabKey>, gone: &[Id], faces: &HashMap<TabKey, Face>) -> Vec<(usize, Ghost<R>)> {
    motion::leaving(rows, gone, |r| tab(r).map(|k| k.id))
        .into_iter()
        .filter_map(|(ix, row)| Some((ix, Ghost { face: faces.get(&tab(&row)?)?.clone(), row })))
        .collect()
}

/// Keeps the rows of tabs that just closed on screen while they sweep off, whatever closed them; the
/// model let them go already. Under the pointer the rows close up at once instead, so the next
/// close button comes to where the last one was; a space switch (`None`) drops them, and a private
/// space keeps none, so nothing of a private tab stays on screen once it is gone.
pub(in crate::ui) fn note_leaving(ui: Ui, gone: Option<Vec<Id>>, private: bool) {
    let Some(gone) = gone else {
        ui.leaving.clear();
        ui.strip_leaving.clear();
        return;
    };
    if gone.is_empty() || private || ui.over_tabs.get() || motion::reduced() {
        return;
    }
    let tab = |r: &Row| match r.kind {
        RowKind::Tab(key) => Some(key),
        _ => None,
    };
    let (rows, strip) = ui.on_screen.with(|o| (left(&o.loose, tab, &gone, &o.faces), left(&o.strip, |(k, _)| Some(*k), &gone, &o.faces)));
    ui.leaving.keep(rows);
    ui.strip_leaving.keep(strip);
}

/// A closed tab's row sweeping off where it stood.
fn leaving_row(face: &Face, depth: usize, channel: MotionChannel, distance: f32) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(CLOSE_GAP))
        .h(move || px(Theme::tab_row()))
        .pl(px(ROW_INSET + depth as f32 * INDENT))
        .pointer_events(PointerEvents::None)
        .bind_motion(&motion::sweep_out(channel, distance))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).flex_none().items_center().justify_center().child(site_tile(face.icon.clone(), &face.host, GLYPH)))
        .child(text(face.title.clone()).text_size(px(TEXT)).text_color(Theme::muted).flex_1().truncate())
        .into_element()
}

fn space_tint(color: &str, private: bool) -> Option<Rgba> {
    (!private).then(|| Theme::profile_color(color)).flatten()
}

fn downloads_button(ui: Ui) -> View {
    let saving = computed(move || {
        ui.read(|s| {
            let saving: Vec<_> = s.transfers.iter().filter(|t| t.state == crate::scripts::TransferState::Saving).map(|t| (t.done, t.total)).collect();
            (!saving.is_empty()).then(|| bar::saved_share(saving))
        })
    });
    let eased = tarn_nsh_shared::motion::progressing(move || saving.get().flatten().unwrap_or(0.));
    view()
        .relative()
        .child(
            glyph_button(glyphs::CIRCLE_ARROW_DOWN, "Downloads", Placement::Bottom, move || ui.toggle(Screen::Downloads))
                .element_ref(&ui.popovers.downloads)
                .bg(move || if ui.screen.get() == Screen::Downloads { Theme::selected() } else { Theme::clear() }),
        )
        .child(dynamic(move || {
            saving.get().map(|share| match share {
                Some(share) => view()
                    .absolute()
                    .inset_0()
                    .items_center()
                    .justify_center()
                    .text_color(Theme::accent)
                    .accessible(true)
                    .label(format!("{}% saved", (share * 100.).round()))
                    .child(dynamic(move || progress_ring(eased())))
                    .into_element(),
                None => view().absolute().top(px(5.)).right(px(5.)).w(px(6.)).h(px(6.)).rounded_full().bg(Theme::accent).into_element(),
            })
        }))
}

/// Downloads, the space switcher and the profile, along the sidebar's bottom edge.
fn footer(bar: Bar) -> View {
    let ui = bar.ui;
    let space = button()
        .accessibility_label(move || {
            SharedString::from(format!("Space {}", ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default())))
        })
        .on_press(move || open_menu(bar, Target::Space, Point::new(Points(0.), Points(0.))))
        .element_ref(&ui.popovers.new_space)
        .min_w(px(0.))
        .h(px(BUTTON))
        .px_2()
        .flex_row()
        .items_center()
        .gap_1()
        .rounded(px(Theme::radius_row()))
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .child(dynamic(move || {
            ui.read(|s| {
                s.model.current_space().filter(|c| c.private).map(|c| if s.model.burner_shown() { glyphs::FLAME } else { glyphs::space_icon(&c.space.icon) })
            })
            .map(|glyph| view().text_color(Theme::warning).child(glyphs::icon(glyph, 14.)))
        }))
        .child(
            text(move || SharedString::from(ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default())))
                .text_size(px(TEXT))
                .text_color(Theme::text)
                .truncate(),
        )
        .child(view().text_color(Theme::muted).child(glyphs::icon(glyphs::CHEVRON_UP, 12.)));
    let profile = dynamic(move || {
        let (name, color) = ui
            .read_data(|s| {
                let c = s.model.current_space()?;
                let p = s.core.store(c.private).profile(c.space.profile_id).ok()?;
                Some((p.name, p.color))
            })
            .unwrap_or_default();
        let fill = Theme::profile_color(&color).unwrap_or(Theme::faint());
        let initial = name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        Some(
            button()
                .accessibility_label(if name.is_empty() { "Profile".to_owned() } else { format!("Profile {name}") })
                .on_press(move || open_menu(bar, Target::Profile, Point::new(Points(BUTTON), Points(0.))))
                .w(px(BUTTON))
                .h(px(BUTTON))
                .items_center()
                .justify_center()
                .rounded_full()
                .smooth()
                .hover(|s| s.bg(Theme::hover()))
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
                .child(
                    view()
                        .w(px(22.))
                        .h(px(22.))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg(fill)
                        .child(text(initial).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(Theme::on_fill(fill))),
                ),
        )
    });
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(44.))
        .flex_none()
        .px_2()
        .child(view().w(px(BUTTON)).flex_none().child(downloads_button(ui)))
        .child(
            view()
                .flex_1()
                .min_w(px(0.))
                .flex_row()
                .items_center()
                .justify_center()
                .child(themed(move || space_dots(bar)))
                .child(view().relative().min_w(px(0.)).child(space).child(menu_anchor(bar, Target::Space))),
        )
        .child(view().w(px(BUTTON)).flex_none().relative().child(profile).child(menu_anchor(bar, Target::Profile)))
}

fn space_dots(bar: Bar) -> View {
    let ui = bar.ui;
    let (more, dots) = ui.read(|s| {
        let shown = s.space_dots();
        let dots: Vec<_> = shown
            .dots
            .iter()
            .filter_map(|&ix| {
                let space = s.model.spaces.get(ix)?;
                Some(tarn_nsh_shared::sidebar::SpaceDot {
                    ix,
                    name: space.space.name.clone(),
                    color: space.space.color.clone(),
                    private: space.private,
                    current: ix == s.model.space_ix,
                })
            })
            .collect();
        (shown.more + shown.dots.len() - dots.len(), dots)
    });
    let pick = move |ix| {
        motion::space_switch();
        ui.choose_space(ix);
    };
    tarn_nsh_shared::sidebar::space_dots(dots, more, pick, move || open_menu(bar, Target::Space, Point::new(Points(0.), Points(0.))))
}

fn background(ui: Ui) -> AnyElement {
    themed(move || {
        let tint = ui.read(|s| s.model.current_space().and_then(|c| space_tint(&c.space.color, c.private)));
        view().absolute().inset_0().rounded(px(Theme::radius_tile())).paint(tint.map_or_else(Theme::sidebar, Theme::sidebar_tinted))
    })
}

pub(super) fn sidebar(ui: Ui) -> impl IntoElement {
    let bar = Bar {
        ui,
        look: look(ui),
        chats_open: signal(true),
        bookmarks_open: signal(false),
        folders: stored(SidebarFolders::default()),
        menu: signal(None),
        layout: computed(move || ui.read(|s| bar::sidebar(&s.model, &s.splits))),
        renaming: signal(None),
        pointer: signal(false),
        slid: signal(None),
        spots: stored(HashMap::new()),
        seen: signal((0., 0.)),
        dragged: signal(None),
    };
    cleanup(move || {
        ui.on_screen.try_with(|o| {
            o.loose.clear();
            o.prune();
        });
    });
    // The tiles stay put above the list, which scrolls beneath them.
    let tile_row = dynamic(move || {
        bar.look.get();
        Some(
            view()
                .flex_none()
                .px(px(TILE_GAP))
                .child(when(move || ui.read(|s| s.model.tabs.iter().any(|t| t.kind == TabKind::Tile)), move || tiles(bar).pb_1())),
        )
    });
    let swipe = Rc::new(Cell::new(Swipe::default()));
    // A change of a sidebar option builds the list again.
    let list = dynamic(move || {
        let look = bar.look.get();
        Some(
            view()
                .flex_col()
                .px(px(TILE_GAP))
                .pb_2()
                .text_size(px(TEXT))
                .child(look.chats.then(|| chats(bar)))
                .child(look.bookmarks.then(|| bookmarks(bar)))
                .child(pinned(bar))
                .child(dynamic(move || ui.read(|s| s.model.top_group()).map(|id| group_card(bar, id))))
                .child(when(move || !ui.read(|s| bar::space_empty(&s.model)), move || tidy(bar)))
                .child(ephemeral(bar)),
        )
    });
    view()
        .flex_col()
        .w(px(WIDTH))
        .flex_none()
        .m(px(MARGIN))
        .mr(px(0.))
        .rounded(px(Theme::radius_tile()))
        .border_1()
        .border_color(Theme::sidebar_edge)
        .shadow(Theme::elevation(6., 24.))
        .child(background(ui))
        .child(view().h(px(TILE_GAP)).flex_none())
        .child(
            over_tabs(ui, view())
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .on_wheel(move |e: &WheelEvent| {
                    let WheelDelta::Points(p) = e.delta else { return };
                    let mut state = swipe.get();
                    let step = state.feed(p.x.0, p.y.0, Instant::now());
                    swipe.set(state);
                    if let Some(step) = step {
                        tarn_nsh_shared::motion::space_switch();
                        if let Some(ix) = ui.read(|s| s.neighbour_space(step)) {
                            ui.choose_space(ix);
                        }
                    }
                })
                .child(tile_row)
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.))
                        .on_layout(move |b: &Bounds<Points>| {
                            if bar.seen.get_untracked().1 != b.size.height.0 {
                                bar.seen.update(|s| s.1 = b.size.height.0);
                            }
                        })
                        .on_scroll(move |e: &ScrollEvent| {
                            leave_list(ui);
                            let (built, height) = bar.seen.get_untracked();
                            if bar::moved_far(built, e.offset.y.0, height) {
                                bar.seen.update(|s| s.0 = e.offset.y.0);
                            }
                        })
                        .child(list),
                ),
        )
        .child(super::super::media::bar(ui, true))
        .child(footer(bar))
}

/// Notes while a pointer is over the tab list, where a close closes the rows up at once.
fn over_tabs(ui: Ui, area: View) -> View {
    cleanup(move || {
        ui.over_tabs.try_with(|o| *o = false);
    });
    area.on_mouse_enter(move |_: &MouseEvent| ui.over_tabs.with(|o| *o = true)).on_mouse_leave(move |_: &MouseEvent| ui.over_tabs.with(|o| *o = false))
}

/// Tabs on top: the pinned tabs as icons, then the others, in a strip under the toolbar. A new
/// tab rises in, a closed one leaves its ghost to sweep off, and the selected chip's fill eases.
pub(super) fn strip(ui: Ui) -> impl IntoElement {
    let strip = computed(move || ui.read(|s| bar::strip(&s.model)));
    cleanup(move || {
        ui.on_screen.try_with(|o| {
            o.strip.clear();
            o.prune();
        });
    });
    let chips = move || {
        let chips: Vec<(TabKey, bool)> = strip.with(|t| t.pinned.iter().map(|k| (*k, true)).chain(t.tabs.iter().map(|k| (*k, false))).collect());
        ui.on_screen.with(|o| {
            o.strip.clone_from(&chips);
            o.prune();
        });
        ui.strip_leaving.around(&chips.into_iter().map(Ghost::bare).collect::<Vec<_>>())
    };
    over_tabs(ui, view())
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(MARGIN))
        .pb(px(MARGIN))
        .accessible(true)
        .label("Tabs")
        .child(each(
            chips,
            |(gone, g): &(bool, Ghost<(TabKey, bool)>)| (*gone, g.row.0),
            move |item, _| match item.get_untracked() {
                (true, ghost) => view()
                    .style_when(move || !ghost.row.1, |s| s.flex_1().min_w(px(0.)).max_w(px(200.)))
                    .child(leaving_row(&ghost.face, 0, MotionChannel::TranslateY, motion::TILE_RISE))
                    .into_element(),
                (false, g) => strip_chip(ui, g.row),
            },
        ))
        .child(glyph_button(glyphs::PLUS, "New Tab", Placement::Bottom, move || {
            tarn_nsh_shared::motion::animate_next(tarn_nsh_shared::motion::POP);
            bars::open_new_tab(ui)
        }))
}

fn strip_chip(ui: Ui, (key, pinned): (TabKey, bool)) -> AnyElement {
    let active = move || ui.read(|s| s.model.active == Some(key));
    let title = move || noted_title(ui, key);
    let rise = if ui.arrived.take(key.id) { spring_in(MotionChannel::TranslateY, motion::TILE_RISE) } else { motion() };
    let chip = pressable_view()
        .test_id("strip-tab")
        .label(title)
        .on_press(move |_: &PressEvent| activate(ui, key))
        .flex_row()
        .items_center()
        .h(move || px(Theme::tab_row()))
        .gap(px(8.))
        .rounded(px(Theme::radius_row()))
        .relative()
        .bg(move || if active() && Theme::liquid().is_none() { Theme::selected() } else { Theme::clear() })
        .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed())))
        .style_with(move |s| if active() && Theme::liquid().is_none() { s.shadow(Theme::raise()) } else { s })
        .smooth()
        .bind_motion(&rise)
        .child(view().absolute().inset_0().rounded(px(Theme::radius_row())).liquid_when(active))
        .child(view().w(px(GLYPH)).h(px(GLYPH)).flex_none().items_center().justify_center().child(tab_icon(ui, key, GLYPH, 14.)));
    if pinned {
        return chip.w(move || px(Theme::tab_row() + 6.)).justify_center().into_element();
    }
    chip.flex_1()
        .min_w(px(0.))
        .max_w(px(200.))
        .pl(px(ROW_INSET))
        .pr(px(2.))
        .child(
            text(title)
                .text_size(px(TEXT))
                .text_color(move || if ui.read(|s| asleep(s, key)) && !active() { Theme::asleep() } else { Theme::text() })
                .style_when(active, |s| s.font_weight(FontWeight::MEDIUM))
                .flex_1()
                .truncate(),
        )
        .child(glyph_button(glyphs::CLOSE, "Close Tab", Placement::Bottom, move || {
            tarn_nsh_shared::motion::animate_next(tarn_nsh_shared::motion::POP);
            act(ui, |s| s.close_or_unload(key))
        }))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_drawn_as_a_row_or_a_chip_keeps_its_face_when_the_other_goes() {
        let key = |id| TabKey { private: false, id };
        let mut on = OnScreen {
            loose: vec![Row { kind: RowKind::Tab(key(1)), depth: 0 }],
            strip: vec![(key(1), false), (key(2), false)],
            faces: [1, 2, 3].into_iter().map(|id| (key(id), Face::default())).collect(),
        };
        on.prune();
        assert!(on.faces.contains_key(&key(1)) && on.faces.contains_key(&key(2)));
        assert!(!on.faces.contains_key(&key(3)), "a tab drawn nowhere keeps no face");
        on.strip.clear();
        on.prune();
        assert!(on.faces.contains_key(&key(1)), "the strip going leaves the row's face");
        assert!(!on.faces.contains_key(&key(2)));
    }
}
