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
use std::time::Instant;

use browser_core::hover::{CLOSE_DELAY, EDGE_WIDTH, GRACE, Hover};
use nsh_core::prelude::*;
use tarn_nsh_shared::sidebar::{MARGIN, WIDTH};

use super::{Screen, Ui};
use crate::theme::TOOLBAR_HEIGHT;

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
    let pointer = signal(false);
    view()
        .flex_1()
        .relative()
        .on_mouse_move(move |e: &MouseEvent| {
            if e.pressed_button.is_none() && !pointer.get_untracked() {
                pointer.set(true);
            }
        })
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
        .child(when(mac, move || floating_sidebar(ui, pointer)))
        .child(when(mac, move || sidebar::hover_card(ui)))
        .child(when(mac, move || popovers::popovers(ui)))
        .child(when(mac, move || settings::window(ui)))
        .child(when(mac, move || input::bindings(ui)))
        .child(when(mac, move || input::switcher(ui)))
}

/// With Hide sidebar automatically, the hidden sidebar comes over the page while a pointer rests
/// at the left edge below the toolbar, by the same rules as on Linux (`browser_core::hover`).
fn floating_sidebar(ui: Ui, pointer: Signal<bool>) -> Vec<AnyElement> {
    let hover = signal(Hover::default());
    let busy = signal(false);
    let serial = stored(0_u64);
    let hidden = computed(move || ui.read_data(|s| s.switch_on(browser_core::prefs::AUTO_HIDE_SIDEBAR) && !s.sidebar_open && !s.tabs_on_top()));
    let moved = move |x: f32, y: f32, pressed: bool| {
        let reach = WIDTH + MARGIN + GRACE;
        let mut changed = false;
        hover.update(|h| changed = h.moved(x, y, pressed, reach, 0. ..f32::MAX, Instant::now()));
        if changed {
            schedule(hover, busy, serial);
        }
    };
    let card = move |inside: bool| {
        hover.update(|h| h.card(inside, Instant::now()));
        schedule(hover, busy, serial);
    };
    effect(move || {
        if !hidden.get() {
            untracked(|| hover.update(|h| h.closed()));
        }
    });
    let edge = move || {
        view()
            .absolute()
            .left(px(0.))
            .top(px(TOOLBAR_HEIGHT))
            .bottom(px(0.))
            .w(px(EDGE_WIDTH))
            .on_mouse_move(move |e: &MouseEvent| moved(e.position.x.0, e.position.y.0, e.pressed_button.is_some()))
            .on_mouse_leave(move |e: &MouseEvent| moved(EDGE_WIDTH, e.position.y.0, false))
    };
    let floating = move || {
        view()
            .absolute()
            .left(px(0.))
            .top(px(TOOLBAR_HEIGHT))
            .bottom(px(0.))
            .pr(px(GRACE))
            .flex_row()
            .on_mouse_enter(move |_: &MouseEvent| card(true))
            .on_mouse_leave(move |_: &MouseEvent| card(false))
            .child(sidebar::sidebar(ui, Some(busy)))
    };
    let open = computed(move || hover.with(|h| h.open));
    vec![when(move || pointer.get() && hidden.get() && !open.get(), edge).into_element(), when(move || hidden.get() && open.get(), floating).into_element()]
}

/// Opens or closes the floating sidebar once its wait is over; a close waits while it is busy.
fn schedule(hover: Signal<Hover>, busy: Signal<bool>, serial: Stored<u64>) {
    let mut ticket = 0;
    serial.with(|n| {
        *n += 1;
        ticket = *n;
    });
    let Some((open, wait)) = hover.with_untracked(|h| h.next(Instant::now())) else { return };
    let wait = match (wait.is_zero(), open) {
        (true, true) => return hover.update(|h| h.opened()),
        (true, false) if !busy.get_untracked() => return hover.update(|h| h.closed()),
        (true, false) => CLOSE_DELAY,
        (false, _) => wait,
    };
    drop(set_timeout(wait, move || {
        if serial.try_with(|n| *n == ticket) == Some(true) {
            schedule(hover, busy, serial);
        }
    }));
}

/// The sidebar at the window's side, sliding in and out as `ui.slide` says.
fn sliding_sidebar(ui: Ui) -> View {
    view()
        .flex_row()
        .justify_end()
        .flex_none()
        .w(move || px((WIDTH + MARGIN) * ui.slide.shown()))
        .style_when(move || ui.slide.shown() < 1., |s| s.overflow_hidden())
        .child(view().flex_row().flex_none().w(px(WIDTH + MARGIN)).child(sidebar::sidebar(ui, None)))
}
