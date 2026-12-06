// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod input;
pub(super) mod popovers;
pub(super) mod settings;
mod sidebar;
mod toolbar;

pub(super) use input::TouchKeys;
pub(super) use settings::shortcuts;
pub(super) use sidebar::{Ghost, OnScreen, note_leaving};
pub(super) use toolbar::{Sectioned, item_actions, open_entry, run_action, sections};

use std::cell::Cell;

use nsh_core::prelude::*;
use tarn_nsh_shared::sidebar::{MARGIN, WIDTH};

use super::{Screen, Ui};

pub(super) fn owns(screen: Screen) -> bool {
    settings::owns(screen) || popovers::owns(screen) || screen == Screen::Assistant
}

pub(super) fn pane_width() -> f32 {
    settings::pane_width()
}

pub(super) fn open_palette(ui: Ui) {
    toolbar::open_palette(ui);
}

pub(super) fn back_from(screen: Screen) -> Screen {
    settings::up(screen).unwrap_or(Screen::Browse)
}

pub(super) fn frame<T: IntoElements, B: IntoElements>(
    ui: Ui,
    touch_top: impl Fn() -> T + 'static,
    content: impl IntoElement,
    touch_bottom: impl Fn() -> B + 'static,
) -> View {
    let mac = move || ui.mac.get();
    let open = computed(move || (ui.mac.get(), ui.read_data(|s| (s.sidebar_open, s.tabs_on_top()))));
    let was = Cell::new(None);
    effect(move || {
        let now = open.get();
        // Only Show and Hide Sidebar slide; a layout switch or tabs on top show it as it is at once.
        let slides = was.replace(Some(now)).is_some_and(|(mac, (_, top))| (mac, top) == (now.0, now.1.1));
        let shown = now.0 && now.1.0 && !now.1.1;
        untracked(|| if slides { ui.slide.to(shown, ui.area.get_untracked().size.width.0, WIDTH + MARGIN) } else { ui.slide.set(shown) });
    });
    let out = computed(move || ui.slide.shown() > 0.);
    view()
        .flex_1()
        .relative()
        .child(
            view()
                .flex_1()
                .flex_row()
                .child(when(move || out.get(), move || sliding_sidebar(ui)))
                .child(
                    view()
                        .flex_1()
                        .relative()
                        .child(when(move || !mac(), touch_top))
                        .child(when(mac, move || toolbar::toolbar(ui)))
                        .child(when(move || mac() && ui.read_data(|s| s.tabs_on_top()), move || sidebar::strip(ui)))
                        .child(content)
                        .child(when(move || !mac(), touch_bottom))
                        .child(when(mac, move || toolbar::palette(ui))),
                )
                .child(when(move || mac() && ui.screen.get() == Screen::Assistant, move || super::assistant::column(ui))),
        )
        .child(when(mac, move || sidebar::hover_card(ui)))
        .child(when(mac, move || popovers::popovers(ui)))
        .child(when(mac, move || settings::window(ui)))
        .child(when(mac, move || input::bindings(ui)))
        .child(when(mac, move || input::switcher(ui)))
}

/// The sidebar at the window's side, sliding in and out as `ui.slide` says.
fn sliding_sidebar(ui: Ui) -> View {
    view()
        .flex_row()
        .justify_end()
        .flex_none()
        .w(move || px((WIDTH + MARGIN) * ui.slide.shown()))
        .style_when(move || ui.slide.shown() < 1., |s| s.overflow_hidden())
        .child(view().flex_row().flex_none().w(px(WIDTH + MARGIN)).child(sidebar::sidebar(ui)))
}
