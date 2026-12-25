// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::shortcuts::{self, Action, Keystrokes};
use browser_core::switcher::{COMMIT_DELAY, SHOW_DELAY, Switcher};
use browser_core::tabs::TabKey;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use serde_json::Value;
use std::rc::Rc;
use tarn_nsh_shared::keys::HardwareKeys;

use super::super::{Screen, Ui, bars};

const ALWAYS: KeyOptions = KeyOptions {
    scope: KeyScope::Window,
    when: When::Always,
    repeat: false,
    pass_through: false,
    for_focus: false,
    over_focused: nsh_core::keymap::OverFocused::Never,
};

fn select_tab(ui: Ui, action: Action) {
    let target = ui.read(|s| match action {
        Action::SelectTab(n) => s.model.slot(usize::from(n)),
        Action::LastTab => s.model.slot(9),
        Action::NextTab => s.model.cycled(true),
        Action::PreviousTab => s.model.cycled(false),
        _ => None,
    });
    activate(ui, target);
}

fn activate(ui: Ui, target: Option<TabKey>) {
    if let Some(key) = target {
        ui.act(|s| {
            s.activate(key);
            Vec::new()
        });
        ui.show(Screen::Browse);
    }
}

fn recent_tab(ui: Ui, forward: bool) {
    let mut open = ui.switcher.get_untracked();
    ui.read(|s| Switcher::press(&mut open, &s.model, forward, tarn_nsh_shared::switcher::PER_ROW));
    let Some(presses) = open.as_ref().map(|s| s.presses) else { return };
    if ui.switcher.with_untracked(Option::is_none) {
        ui.show(Screen::Browse);
    }
    let first = open.as_ref().is_some_and(|s| s.opened == presses);
    if first {
        crate::ui::gesture::remember(ui);
    }
    ui.switcher.set(open);
    ui.root.run(|| {
        if first {
            drop(set_timeout(SHOW_DELAY, move || {
                if ui.switcher.with_untracked(|s| s.as_ref().is_some_and(|s| s.opened == presses)) {
                    ui.switcher.update(|s| s.iter_mut().for_each(|s| s.shown = true));
                }
            }));
        }
        drop(set_timeout(COMMIT_DELAY, move || {
            if ui.switcher.with_untracked(|s| s.as_ref().map(|s| s.presses)) == Some(presses) {
                commit(ui);
            }
        }))
    });
}

fn commit(ui: Ui) {
    let open = ui.switcher.get_untracked();
    ui.switcher.set(None);
    activate(ui, open.map(|s| s.selected()));
}

/// The recent-tab strip; it fades out once it closes.
pub(super) fn switcher(ui: Ui) -> impl IntoElement {
    tarn_nsh_shared::motion::presence_with(
        move || ui.switcher.get().filter(|s| s.shown),
        |_| false,
        move |current, fade| dynamic(move || strip(ui, current.get()).bind_motion(&fade)),
    )
}

fn strip(ui: Ui, open: Switcher) -> View {
    // A tab closed while the strip is open drops out of it rather than leaving an empty card.
    let keys: Vec<TabKey> = untracked(|| ui.read(|s| open.order.iter().copied().filter(|k| s.model.tab(*k).is_some()).collect()));
    let cards = untracked(|| {
        ui.read(|s| {
            let card = |key: &TabKey| {
                let url = s.tab_url(*key);
                tarn_nsh_shared::switcher::Card { icon: s.site_icon(&url), host: super::sidebar::host(&url), title: s.tab_title(*key), snapshot: None }
            };
            keys.iter().map(card).collect::<Vec<_>>()
        })
    });
    let cards = cards
        .into_iter()
        .zip(&keys)
        .map(|(card, key)| tarn_nsh_shared::switcher::Card { snapshot: crate::ui::gesture::still(ui, *key).map(|png| png.to_string()), ..card })
        .collect();
    let selected = keys.iter().position(|k| *k == open.selected()).unwrap_or(0);
    let pick = move |ix: usize| {
        if let Some(key) = keys.get(ix).copied() {
            ui.switcher.update(|s| s.iter_mut().for_each(|s| s.pick(key)));
        }
        commit(ui);
    };
    tarn_nsh_shared::switcher::strip(
        cards,
        selected,
        "Tab to move · Return or a pause switches · Esc to stay",
        pick,
        move || commit(ui),
        move || ui.switcher.set(None),
    )
}

/// The hardware keyboard's keys, with Tarn's rebound shortcuts.
pub fn keys() -> HardwareKeys {
    HardwareKeys { os: os(), apple: apple_keys(), offered }
}

/// The keys `action` is bound to now, as the keyboard labels them.
pub(super) fn shown_keys(ui: Ui) -> impl Fn(Action) -> Option<String> {
    let k = keys();
    let map = Rc::new(ui.read_data(|s| shortcuts::keymap(&k, &shortcuts::stored(&s.core.disk))));
    move |action| map.iter().find(|(_, a)| *a == action).map(|(keys, _)| k.display(keys))
}

pub(super) fn keys_for(ui: Ui, action: Action) -> Option<String> {
    shown_keys(ui)(action)
}

pub(super) fn offered(action: Action) -> bool {
    !matches!(
        action,
        Action::CloseAllTabs
            | Action::NewGroup
            | Action::ToggleSplitView
            | Action::FocusNextPane
            | Action::FocusPreviousPane
            | Action::SwapPanes
            | Action::RotateSplitLayout
            | Action::RemoveFromSplitView
            | Action::StopLoading
            | Action::FindNext
            | Action::FindPrevious
            | Action::CopyMarkdownLink
            | Action::PictureInPicture
            | Action::ToggleInspector
            | Action::ToggleLibrary
            | Action::NewWindow
            | Action::CloseWindow
            | Action::Minimize
            | Action::ToggleFullScreen
            | Action::HideTarn
            | Action::HideOthers
            | Action::ToggleShortcuts
    )
}

fn zoom(ui: Ui, delta: f64) {
    ui.act(|s| s.zoom_by(delta));
}

fn run(ui: Ui, action: Action) {
    match action {
        Action::NewTab => bars::open_new_tab(ui),
        Action::OpenFile => super::super::panels::open_file(ui),
        Action::OpenLocation | Action::CommandBar => {
            ui.show(Screen::Browse);
            ui.edit_address();
        }
        Action::CloseTab => ui.act(|s| {
            if let Some(key) = s.model.active {
                s.close_or_unload(key);
            }
            Vec::new()
        }),
        Action::ReopenClosedTab => ui.act(|s| {
            if !s.reopen_closed() {
                s.notice = Some("No closed tab to reopen.".into());
            }
            Vec::new()
        }),
        Action::NextTab | Action::PreviousTab | Action::LastTab | Action::SelectTab(_) => select_tab(ui, action),
        Action::RecentTab | Action::RecentTabBack => recent_tab(ui, action == Action::RecentTab),
        Action::Reload => ui.act(|s| s.active_command("reload", Value::Null)),
        Action::ReloadFromOrigin => ui.act(|s| s.active_command("reloadFromOrigin", Value::Null)),
        Action::Back => ui.act_on_screen(|s| s.active_command("back", Value::Null)),
        Action::Forward => ui.act_on_screen(|s| s.active_command("forward", Value::Null)),
        Action::Find => ui.show(Screen::Find),
        Action::FindInTabs => ui.toggle(Screen::FindTabs),
        Action::ZoomIn => zoom(ui, 0.1),
        Action::ZoomOut => zoom(ui, -0.1),
        Action::ZoomReset => zoom(ui, 0.0),
        Action::CopyLink => ui.copy_link(None, false),
        Action::CopyCleanLink => ui.copy_link(None, true),
        Action::TakeScreenshot => ui.act(|s| s.take_screenshot()),
        Action::Print => ui.act(|s| s.print()),
        Action::BookmarkTab => super::super::bookmarks::bookmark_tab(ui, None),
        Action::ManageBookmarks => ui.toggle(Screen::Bookmarks(None)),
        Action::ToggleReader => ui.act(|s| if s.offers_reader() { s.open_reader() } else { Vec::new() }),
        Action::ShowHistory => ui.toggle(Screen::History),
        Action::ToggleDownloads => ui.toggle(Screen::Downloads),
        Action::NewSpace if ui.read(|s| s.can_add_space()) => ui.toggle(Screen::SpaceNew),
        Action::NewSpace => {}
        Action::PrivateSpace => {
            ui.act(|s| {
                if s.model.private() {
                    s.close_private()
                } else {
                    s.enter_private()
                }
                Vec::new()
            });
            ui.show(Screen::Browse);
        }
        Action::BurnerTab => {
            ui.act(|s| {
                if !s.in_burner() && !<crate::data::Data as crate::data::Platform>::private_process() {
                    s.open_burner();
                }
                Vec::new()
            });
            ui.show(Screen::Browse);
        }
        Action::Settings => ui.toggle(Screen::Settings),
        Action::SwitchSpace(n) => {
            let Some(ix) = ui.read(|s| s.spaces().get(usize::from(n) - 1).map(|i| i.ix)) else { return };
            tarn_nsh_shared::motion::space_switch();
            ui.show(Screen::Browse);
            ui.choose_space(ix);
        }
        Action::TogglePin => ui.act(|s| {
            if let Some(key) = s.model.active {
                s.toggle_pin(key);
            }
            Vec::new()
        }),
        Action::ToggleSidebar => ui.act(|s| {
            s.toggle_sidebar();
            Vec::new()
        }),
        Action::ToggleTabsOnTop => ui.act(|s| {
            s.toggle_tabs_on_top();
            Vec::new()
        }),
        Action::CloseAllTabs
        | Action::NewGroup
        | Action::ToggleSplitView
        | Action::FocusNextPane
        | Action::FocusPreviousPane
        | Action::SwapPanes
        | Action::RotateSplitLayout
        | Action::RemoveFromSplitView
        | Action::StopLoading
        | Action::FindNext
        | Action::FindPrevious
        | Action::CopyMarkdownLink
        | Action::PictureInPicture
        | Action::ToggleInspector
        | Action::ToggleLibrary
        | Action::NewWindow
        | Action::CloseWindow
        | Action::Minimize
        | Action::ToggleFullScreen
        | Action::HideTarn
        | Action::HideOthers
        | Action::ToggleShortcuts => {}
    }
}

pub(super) fn bindings(ui: Ui) -> impl IntoElement {
    let fixed = (1..=shortcuts::SELECTABLE_TABS).map(Action::SelectTab).chain((1..=shortcuts::SWITCHABLE_SPACES).map(Action::SwitchSpace));
    for (keys, action) in fixed.filter_map(|a| Some((shortcuts::default_keys(a, keys().keyboard())?, a))) {
        on_key_with(&keys, ALWAYS, move |_| run(ui, action));
    }
    let map = computed(move || {
        let k = keys();
        ui.read_data(|s| shortcuts::keymap(&k, &shortcuts::stored(&s.core.disk)))
    });
    on_key_with("mod+z", KeyOptions { when: When::NotEditing, ..KeyOptions::default() }, move |_| {
        if ui.read(|s| s.model.next_undo_is_sort(&s.core)) {
            tarn_nsh_shared::motion::resort();
        }
        ui.act(|s| {
            s.undo_last();
            Vec::new()
        })
    });
    dynamic(move || {
        for (keys, action) in map.get() {
            on_key_with(&keys, ALWAYS, move |_| run(ui, action));
        }
        Some(view())
    })
}
