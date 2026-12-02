// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::split::{self, Divider, Share};
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;

use super::Ui;
use crate::theme::Theme;

const GRIP: f32 = 24.;
/// How far a finger moves before a press on a header becomes a drag, or stops counting as a tap on a divider.
const SLOP: f32 = 10.;
const DOUBLE_TAP_MS: f64 = 350.;

thread_local!(static RESIZING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Whether a divider is held, so the panes follow the finger rather than move after it.
pub(super) fn resizing() -> bool {
    RESIZING.get()
}

fn hold(held: Signal<bool>, holding: &std::cell::Cell<bool>, on: bool) {
    held.set(on);
    holding.set(on);
    RESIZING.set(on);
}

/// `e`'s finger in the page area's points.
fn in_area(ui: Ui, e: &ResponderEvent) -> (f32, f32, Size<Points>) {
    let area = ui.area.get_untracked();
    (e.page.x.0 - area.origin.x.0, e.page.y.0 - area.origin.y.0, area.size)
}

/// The pane of the split on screen under `e`'s finger.
fn pane_under(ui: Ui, e: &ResponderEvent) -> Option<TabKey> {
    let (x, y, size) = in_area(ui, e);
    let (width, height) = (size.width.0, size.height.0);
    ui.read(|s| {
        let split = s.shown_split()?;
        let rects: Vec<split::Rect> = split.layout().into_iter().map(|(px, py, w, h)| (px * width, py * height, w * width, h * height)).collect();
        split::pane_at(&rects, x, y).map(|ix| split.panes()[ix])
    })
}

/// A pane's header that, dragged onto another pane, swaps the two; a tap still reaches its buttons.
pub(super) fn draggable(ui: Ui, key: TabKey, header: View) -> View {
    let other = move |e: &ResponderEvent| pane_under(ui, e).filter(|k| *k != key);
    header
        .claim_touches(TouchClaim::on_move().ask(|r: &ClaimRequest| {
            let d = r.event.gesture.delta;
            if d.x.0.abs().max(d.y.0.abs()) > SLOP {
                r.claim();
            }
        }))
        .on_responder_grant(move |_: &ResponderEvent| ui.dragging.set(Some((key, None))))
        .on_responder_move(move |e: &ResponderEvent| {
            let over = Some((key, other(e)));
            if ui.dragging.get_untracked() != over {
                ui.dragging.set(over);
            }
        })
        .on_responder_release(move |e: &ResponderEvent| {
            ui.dragging.set(None);
            if let Some(target) = other(e) {
                ui.act_on_screen(|s| {
                    s.splits.swap(key, target);
                    Vec::new()
                });
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| ui.dragging.set(None))
}

/// A sidebar row that, swiped sideways onto the page outside a split, splits the page on the side
/// it is let go; an upright swipe still scrolls the list and a tap still reaches the row.
pub(super) fn swipe_to_page(ui: Ui, key: TabKey, held_still: impl Fn() -> bool + 'static, row: View) -> View {
    // A row removed mid-swipe sends no release.
    let swiping = Rc::new(std::cell::Cell::new(false));
    cleanup({
        let swiping = swiping.clone();
        move || {
            if swiping.get() {
                ui.page_drop.set(None);
            }
        }
    });
    let side = move |e: &ResponderEvent| {
        let (x, y, size) = in_area(ui, e);
        let over = x >= 0. && y >= 0. && x < size.width.0 && y < size.height.0;
        ui.read(|s| s.splits.drop_side(s.model.active, key, x / size.width.0.max(1.))).filter(|_| over)
    };
    row.claim_touches(TouchClaim::on_move().ask(move |r: &ClaimRequest| {
        let d = r.event.gesture.delta;
        if d.x.0 > SLOP && d.x.0 > d.y.0.abs() * 2. && !held_still() {
            r.claim();
        }
    }))
    .on_responder_move({
        let swiping = swiping.clone();
        move |e: &ResponderEvent| {
            swiping.set(true);
            let over = side(e);
            if ui.page_drop.get_untracked() != over {
                ui.page_drop.set(over);
            }
        }
    })
    .on_responder_release({
        let swiping = swiping.clone();
        move |e: &ResponderEvent| {
            swiping.set(false);
            ui.page_drop.set(None);
            if let Some(before) = side(e) {
                ui.act_on_screen(|s| {
                    s.drop_beside(key, before);
                    Vec::new()
                });
            }
        }
    })
    .on_responder_terminate(move |_: &ResponderEvent| {
        swiping.set(false);
        ui.page_drop.set(None);
    })
}

pub(super) fn drop_zone(ui: Ui) -> impl IntoElement {
    dynamic(move || ui.page_drop.get().map(tarn_nsh_shared::page_overlay::split_drop_zone))
}

/// The handles on the dividers of the split on screen.
pub(super) fn dividers(ui: Ui) -> impl IntoElement {
    // Hidden while the panes move, so a handle never stands where no edge is yet.
    let moving = computed(move || ui.read(|s| s.model.active).is_some_and(|key| ui.panes.share(key).is_some()));
    let lines = move || {
        if ui.wide() && ui.browsing() && !moving.get() { ui.read(|s| s.shown_split().map(|s| s.dividers()).unwrap_or_default()) } else { Vec::new() }
    };
    each(lines, |(divider, _): &(Divider, Share)| *divider == Divider::Column, move |line, _| grip(ui, line))
}

/// Dragging resizes; a double tap evens the panes out again.
fn grip(ui: Ui, line: ReadSignal<(Divider, Share)>) -> impl IntoElement {
    let divider = line.get_untracked().0;
    let column = divider == Divider::Column;
    let held = signal(false);
    // A grip removed while held sends no release.
    let holding = Rc::new(std::cell::Cell::new(false));
    cleanup({
        let holding = holding.clone();
        move || {
            if holding.get() {
                RESIZING.set(false);
            }
        }
    });
    let tapped = signal(f64::NEG_INFINITY);
    let resize = move |share: f32| {
        ui.act_on_screen(|s| {
            if let Some(active) = s.model.active {
                s.splits.resize(active, divider, share);
            }
            Vec::new()
        })
    };
    let pill = view().rounded_full().bg(move || if held.get() { Theme::accent() } else { Theme::faint() });
    view()
        .absolute()
        .z_index(1)
        .items_center()
        .justify_center()
        .style_with(move |s| {
            let (_, (x, y, w, h)) = line.get();
            let s = s.left(relative(x)).top(relative(y));
            if column { s.w(px(GRIP)).h(relative(h)).ml(px(-GRIP / 2.)) } else { s.w(relative(w)).h(px(GRIP)).mt(px(-GRIP / 2.)) }
        })
        .accessible(true)
        .label(if column { "Column divider" } else { "Row divider" })
        .test_id(if column { "column-divider" } else { "row-divider" })
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant({
            let holding = holding.clone();
            move |_: &ResponderEvent| hold(held, &holding, true)
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let (x, y, size) = in_area(ui, e);
            resize(if column { split::ratio_at(x, size.width.0) } else { split::ratio_at(y, size.height.0) });
        })
        .on_responder_release({
            let holding = holding.clone();
            move |e: &ResponderEvent| {
                hold(held, &holding, false);
                let d = e.gesture.delta;
                if d.x.0.abs().max(d.y.0.abs()) > SLOP {
                    return;
                }
                if e.timestamp - tapped.get_untracked() > DOUBLE_TAP_MS {
                    return tapped.set(e.timestamp);
                }
                tapped.set(f64::NEG_INFINITY);
                ui.act_on_screen(|s| {
                    if let Some(active) = s.model.active {
                        s.splits.equalise(active);
                    }
                    Vec::new()
                });
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| hold(held, &holding, false))
        .child(if column { pill.w(px(4.)).h(px(36.)) } else { pill.w(px(36.)).h(px(4.)) })
}
