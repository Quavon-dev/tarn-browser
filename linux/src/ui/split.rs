// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::split::{self, Divider, Rect, Share};
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;
use nsh_core::{LayoutCurve, LayoutTransition};

use super::{Ui, act, read, site_tile, tab_menu};
use crate::browser::Browser;
use crate::controls::{body, icon_button, small};
use crate::icons;
use crate::snapshot::Pane;
use crate::theme::Theme;

const GAP: f32 = 8.;
const HEADER: f32 = 30.;
/// Remove from Split View and Close Tab, side by side, and the header's gap before them.
const BUTTONS: f32 = 56.;
const BUTTONS_GAP: f32 = 8.;
/// The narrowest pane whose header names the host beside the title.
const HOST_ROOM: f32 = 380.;

/// A pane's card in a page area `size` big: its share, with half the gap on every inner edge.
fn card_rect((x, y, w, h): Share, (width, height): (f32, f32)) -> Rect {
    let inner = |at: f32| at > 1e-4 && at < 1. - 1e-4;
    let half = |at: f32| if inner(at) { GAP / 2. } else { 0. };
    let (left, right, top, bottom) = (half(x), half(x + w), half(y), half(y + h));
    (x * width + left, y * height + top, (w * width - left - right).max(0.), (h * height - top - bottom).max(0.))
}

/// Where a pane's page goes: its card below the header, inside the card's border.
fn page_rect((x, y, w, h): Rect) -> Rect {
    (x + 1., y + HEADER, (w - 2.).max(0.), (h - HEADER - 1.).max(0.))
}

/// Where the web view of `key` at `pane` of the split on screen goes; the active tab's alone fills the area.
pub(super) fn view_rect(ui: Ui, key: TabKey, active: bool, pane: Option<usize>) -> Rect {
    let area = ui.area.get();
    match pane {
        Some(ix) => ui
            .panes
            .share(key)
            .or_else(|| ui.snap.with(|s| s.split.as_ref().and_then(|v| v.layout.get(ix).copied())))
            .map(|share| page_rect(card_rect(share, area)))
            .unwrap_or_default(),
        // The drop zone is drawn below the page's native view, so the page steps into the half the drop leaves it.
        None if active && let Some(before) = ui.page_drop.get() => (if before { area.0 / 2. } else { 0. }, 0., area.0 / 2., area.1),
        None if active => match ui.snap.with(|s| s.responsive) {
            Some(preset) => {
                let fit = devkit::responsive::fit(&preset, area.0, area.1);
                (fit.x, fit.y, fit.width, fit.height)
            }
            None => ui.panes.share(key).map_or((0., 0., area.0, area.1), |(x, y, w, h)| (x * area.0, y * area.1, w * area.0, h * area.1)),
        },
        None => Rect::default(),
    }
}

/// Drops the dragged tab on `key`'s row or pane header, where the drop was named.
pub(super) fn drop_on(ui: Ui, key: TabKey) {
    let dragged = ui.dragging.get_untracked().filter(|_| ui.split_drop.with_untracked(|d| d.is_some_and(|(k, _)| k == key)));
    if let Some(dragged) = dragged {
        release(ui);
        act(ui, |b| b.drop_on_pane(key, dragged));
    }
}

/// Drops the dragged tab on `key`'s sidebar row: in the row's middle it splits as named, near its
/// edges it moves the tab above the row, or below it when `below`.
pub(super) fn drop_on_row(ui: Ui, key: TabKey, below: bool) {
    match ui.dragging.get_untracked().filter(|d| *d != key && ui.split_drop.with_untracked(|s| s.is_none_or(|(k, _)| k != key))) {
        Some(dragged) => {
            release(ui);
            act(ui, |b| b.move_tab_to(dragged, key, below));
        }
        None => drop_on(ui, key),
    }
}

/// The pointer left the page area; a leave into the page's own native view keeps a point inside it.
pub(super) fn left_page(ui: Ui, e: &MouseEvent) {
    let (x, y) = (e.position.x.0, e.position.y.0);
    let (width, height) = ui.area.get_untracked();
    let inside = x >= 0. && y >= 0. && x < width && y < height;
    if !inside && ui.page_drop.with_untracked(Option::is_some) {
        ui.page_drop.set(None);
    }
}

/// The button came up over the page area: a dragged tab drops on the pane named, or beside the
/// page outside a split.
pub(super) fn released(ui: Ui) {
    if let Some((key, _)) = ui.split_drop.get_untracked() {
        drop_on(ui, key);
    }
    if let (Some(before), Some(dragged)) = (ui.page_drop.get_untracked(), ui.dragging.get_untracked()) {
        release(ui);
        act(ui, |b| b.drop_beside(dragged, before));
    }
}

pub(super) fn edge_hint(ui: Ui, e: &MouseEvent) {
    let (x, y) = (e.page_position.x.0, e.page_position.y.0);
    let (width, height) = ui.size.get_untracked();
    let hint = ui
        .dragging
        .get_untracked()
        .filter(|_| browser_core::tabs::near_edge(x, y, width, height))
        .and_then(|key| read(ui, |b| b.model.tear_off_label(key, b.pref(browser_core::prefs::TEAR_OFF_TEMPORARY))).flatten());
    if ui.tear_hint.get_untracked() != hint {
        ui.tear_hint.set(hint);
    }
}

pub(super) fn edge_layer(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.tear_hint.get().map(|label| {
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .border_1()
                .border_color(Theme::accent())
                .rounded(px(Theme::radius_panel()))
                .items_center()
                .pt_3()
                .child(tarn_nsh_shared::motion::popping_up(
                    view()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(Theme::panel())
                        .border_1()
                        .border_color(Theme::accent())
                        .child(small(label).text_color(Theme::accent_text())),
                ))
        })
    })
    .into_element()
}

/// A release outside the window reaches no view, so leaving the window is the drop.
pub(super) fn dragged_out(ui: Ui) {
    let Some(key) = ui.dragging.get_untracked() else { return };
    release(ui);
    super::tear_off(ui, key);
}

/// Ends a drag or a divider's resize: the button came up, or moves arrive without it after it
/// came up over a page, which keeps the release.
pub(super) fn release(ui: Ui) {
    if ui.dragging.with_untracked(Option::is_some) {
        ui.dragging.set(None);
    }
    if ui.split_drop.with_untracked(Option::is_some) {
        ui.split_drop.set(None);
    }
    if ui.mark_drag.with_untracked(Option::is_some) || ui.mark_drop.with_untracked(Option::is_some) {
        ui.mark_drag.set(None);
        ui.mark_drop.set(None);
    }
    if ui.tear_hint.with_untracked(Option::is_some) {
        ui.tear_hint.set(None);
    }
    if ui.page_drop.with_untracked(Option::is_some) {
        ui.page_drop.set(None);
    }
    if ui.resizing.with_untracked(Option::is_some) {
        ui.resizing.set(None);
    }
}

/// Names what dropping the dragged tab on `key` does while the pointer is over it; `middle` says
/// whether a row's drop point is in its middle, where it splits instead of moving the tab.
pub(super) fn drop_over(ui: Ui, key: TabKey, middle: bool) {
    let does = ui
        .dragging
        .get_untracked()
        .and_then(|dragged| read(ui, |b| b.splits.drop_label(key, dragged).filter(|_| !b.elsewhere.contains(&dragged))).flatten())
        .filter(|_| middle);
    let target = does.map(|does| (key, does));
    if ui.split_drop.get_untracked() != target {
        ui.split_drop.set(target);
    }
}

pub(super) fn drop_leave(ui: Ui, key: TabKey) {
    if ui.split_drop.with_untracked(|d| d.is_some_and(|(k, _)| k == key)) {
        ui.split_drop.set(None);
    }
}

/// The cards, headers and dividers of the split on screen, around its web views.
pub(super) fn layer(ui: Ui) -> AnyElement {
    let shown = computed(move || ui.snap.with(|s| s.split.clone()));
    dynamic(move || {
        let Some(split) = shown.get() else { return ui.page_drop.get().map(tarn_nsh_shared::page_overlay::split_drop_zone) };
        let area = ui.area.get();
        let cards: Vec<View> = split.panes.into_iter().zip(&split.layout).map(|(pane, share)| card(ui, pane, *share, area)).collect();
        let grips: Vec<View> = split.dividers.iter().map(|(divider, line)| grip(ui, *divider, *line, area)).collect();
        Some(view().absolute().inset_0().children(cards).children(grips))
    })
    .into_element()
}

/// The pointer moved over the page area, `e` in its points: a dragged tab names what dropping it
/// on the pane below does, and a held divider follows. Over a page the move reaches the page's
/// element and the area around it, not the layer.
pub(super) fn pointer_moved(ui: Ui, e: &MouseEvent) {
    edge_hint(ui, e);
    let (x, y) = (e.position.x.0, e.position.y.0);
    let (width, height) = ui.area.get_untracked();
    if ui.dragging.with_untracked(Option::is_some) {
        let under = ui.snap.with_untracked(|s| {
            let split = s.split.as_ref()?;
            let cards: Vec<Rect> = split.layout.iter().map(|share| card_rect(*share, (width, height))).collect();
            split::pane_at(&cards, x, y).map(|ix| split.panes[ix].key)
        });
        match under {
            Some(key) => drop_over(ui, key, true),
            None if ui.split_drop.with_untracked(Option::is_some) => ui.split_drop.set(None),
            None => {}
        }
        let side = ui.dragging.get_untracked().filter(|_| x >= 0. && y >= 0. && x < width && y < height).and_then(|dragged| {
            read(ui, |b| b.splits.drop_side(b.model.active, dragged, x / width.max(1.)).filter(|_| !b.elsewhere.contains(&dragged))).flatten()
        });
        if ui.page_drop.get_untracked() != side {
            ui.page_drop.set(side);
        }
        return;
    }
    let Some(divider) = ui.resizing.get_untracked().filter(|_| e.pressed_button.is_some()) else { return };
    let share = match divider {
        Divider::Column => split::ratio_at(x, width),
        Divider::Row => split::ratio_at(y, height),
    };
    super::act_quietly(ui, |b| {
        b.resize_split(divider, share);
    });
}

fn card(ui: Ui, pane: Pane, share: Share, area: (f32, f32)) -> View {
    let Pane { key, title, host, focused } = pane;
    let rect = move || card_rect(ui.panes.share(key).unwrap_or(share), area);
    let w = card_rect(share, area).2;
    let dropping = move || ui.split_drop.with(|d| d.is_some_and(|(k, _)| k == key));
    let roomy = w >= HOST_ROOM && !host.is_empty();
    // Hidden at rest so the title and host keep the width; on hover they slide aside for the buttons.
    let hovered = signal(false);
    let slot = element_ref();
    let shown = move || hovered.get() as u8 as f32;
    let buttons = view()
        .element_ref(&slot)
        .flex_row()
        .flex_shrink_0()
        .justify_end()
        .overflow_hidden()
        .w(move || px(BUTTONS * shown()))
        .ml(move || px(-BUTTONS_GAP * (1. - shown())))
        .opacity(shown)
        .transition_opacity()
        // Shown while one of them has the keyboard, so Tab never lands on a button it cannot see.
        .focus_within(|s| s.w(px(BUTTONS)).ml(px(0.)).opacity(1.))
        .child(icon_button(icons::ARROW_UP_RIGHT, "Remove from Split View", move || act(ui, |b| b.leave_split(key))))
        .child(icon_button(icons::CLOSE, "Close Tab", move || act(ui, |b| b.close_tab(key))));
    let hover = move |on: bool| {
        if !tarn_nsh_shared::motion::reduced() {
            slot.animate_layout(LayoutTransition::new(LayoutCurve::EaseOut, tarn_nsh_shared::motion::FADE.as_secs_f32() * 1000.));
        }
        hovered.set(on);
    };
    let header = view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(HEADER))
        .flex_none()
        .pl(px(10.))
        .pr(px(2.))
        .border_b_1()
        .border_color(Theme::hairline())
        .bg(move || if dropping() || focused { Theme::accent_soft() } else { rgba(0) })
        .accessible(true)
        .label(title.clone())
        .on_press_down(move || ui.dragging.set(Some(key)))
        .on_press(move || {
            act(ui, |b| {
                if b.in_split(key) {
                    b.activate(key)
                }
            })
        })
        .on_mouse_up(move |_: &MouseEvent| drop_on(ui, key))
        .on_context_menu(move |_: &ContextMenuEvent| tab_menu(ui, key))
        .on_mouse_move(move |_: &MouseEvent| drop_over(ui, key, true))
        .on_mouse_enter(move |_: &MouseEvent| hover(true))
        .on_mouse_leave(move |_: &MouseEvent| {
            hover(false);
            drop_leave(ui, key);
        })
        .child(site_tile(ui, &host, 14.))
        .child(body(title).text_color(if focused { Theme::text() } else { Theme::muted() }).flex_1().truncate())
        .children(roomy.then(|| small(host.clone()).text_color(Theme::faint()).max_w(px(w * 0.4)).truncate()))
        .child(dynamic(move || ui.split_drop.with(|d| d.filter(|(k, _)| *k == key).map(|(_, does)| small(does).text_color(Theme::accent_text())))))
        .child(buttons);
    view()
        .absolute()
        .left(move || px(rect().0))
        .top(move || px(rect().1))
        .w(move || px(rect().2))
        .h(move || px(rect().3))
        .flex_col()
        .rounded(px(Theme::radius_page()))
        .overflow_hidden()
        .bg(Theme::page())
        .border_1()
        .border_color(move || if focused || dropping() { Theme::accent_text() } else { Theme::hairline() })
        .child(header)
}

/// The handle on a divider: dragging resizes, a double click evens the panes out again.
fn grip(ui: Ui, divider: Divider, (x, y, w, h): Share, (width, height): (f32, f32)) -> View {
    let column = divider == Divider::Column;
    let held = move || ui.resizing.get() == Some(divider);
    let pill = view().rounded_full().bg(move || if held() { Theme::accent() } else { Theme::faint() });
    let handle = view().absolute().items_center().justify_center().left(px(x * width)).top(px(y * height));
    let handle = if column {
        handle.w(px(GAP)).h(px(h * height)).ml(px(-GAP / 2.)).cursor(Cursor::ColResize).child(pill.w(px(3.)).h(px(32.)))
    } else {
        handle.w(px(w * width)).h(px(GAP)).mt(px(-GAP / 2.)).cursor(Cursor::RowResize).child(pill.w(px(32.)).h(px(3.)))
    };
    let equalise = move |e: &PressEvent| {
        if e.clicks == 2 {
            ui.resizing.set(None);
            act(ui, Browser::equalise_split);
        }
    };
    let name = if column { "Column divider" } else { "Row divider" };
    handle.accessible(true).label(name).on_press_down(move || ui.resizing.set(Some(divider))).on_press(equalise)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_keep_the_gap_between_them_and_reach_the_outer_edges() {
        let area = (1000., 600.);
        assert_eq!(card_rect((0., 0., 0.5, 1.), area), (0., 0., 496., 600.));
        assert_eq!(card_rect((0.5, 0., 0.5, 1.), area), (504., 0., 496., 600.));
        assert_eq!(card_rect((0.5, 0.5, 0.5, 0.5), area), (504., 304., 496., 296.));
        assert_eq!(page_rect((504., 304., 496., 296.)), (505., 334., 494., 265.));
        assert_eq!(page_rect((0., 0., 10., 10.)), (1., 30., 8., 0.), "a pane lower than its header shows no page");
    }
}
