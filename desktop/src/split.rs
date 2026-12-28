// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Split view: two to four tabs side by side in the card. The core keeps which and how wide
//! (`browser_core::split`); each pane is that tab's page, and the one in use is outlined.

use browser_core::command::Connection;
use browser_core::split::{Divider, Split, ratio_at};
use browser_core::tabs::TabKey;
use rune::{Cursor, Drag, El, Phase, PointerButton, PointerEvent, Tx, col, el, row, text};

use crate::design::{self, Palette, motion, radius, size, space, text as type_};
use crate::drag::Target;
use crate::icons::glyph;
use crate::state::{State, Tab};
use crate::tip::{self, Tip};
use crate::views::{connection_mark, host_text, key_id, tab_page};
use crate::web::View;

/// The air between two panes, which is also the handle that resizes them.
const GUTTER: f32 = 7.0;

/// The edge around the pane in use, which has room of its own around every pane.
const RING: f32 = 1.5;

/// How far that edge lies over the page, whose own view may stop a fraction of a point short.
const LAP: f32 = 0.5;

/// The room the user picked between a page and the window, where the design's own is not kept.
fn margin(s: &State) -> Option<f32> {
    browser_core::frame::chosen(&s.core.disk).map(f32::from)
}

/// The frame around a page on its own. Under Liquid Glass it fills the window
/// (`browser_core::frame::GLASS_NOTE`).
pub fn frame(s: &State) -> Option<f32> {
    use browser_core::theme_library::{glass_on, system_glass};
    margin(s).filter(|m| *m > 0.0 && !(glass_on(&s.core.disk) && system_glass()) && !s.responsive())
}

/// A pane's corners.
fn corner(s: &State) -> f32 {
    let own = radius::page();
    browser_core::frame::chosen(&s.core.disk).map_or(own, |m| browser_core::frame::page_radius(m, own))
}

/// Whether a page of the split lies under what this shell draws.
pub fn over_page(s: &State) -> bool {
    shown(s).is_some_and(|split| split.shares().iter().any(|(key, _)| is_webkit(s, *key)))
}

pub fn is_webkit(s: &State, key: TabKey) -> bool {
    s.pages.get(&key).is_some_and(|pg| pg.slot().is_some() && matches!(pg.view, View::WebKit { .. }))
}

/// Whether glass over this pane's page blurs it: the system's a page of WebKit's under it, this shell's
/// own a page it drew.
fn is_blurred(s: &State, key: TabKey) -> bool {
    if s.over_page() {
        return is_webkit(s, key);
    }
    let drawn = |view: &View| matches!(view, View::Chromium(_)) || crate::native::DRAWN && matches!(view, View::WebKit { .. });
    s.liquid() && s.pages.get(&key).is_some_and(|pg| drawn(&pg.view))
}

/// Whether this pane's page runs on under the sidebar, as a page alone does: the only one on the
/// left, and in WebKit, whose view can go below what this shell draws.
pub fn is_flush(s: &State, key: TabKey) -> bool {
    let full = |(x, _, _, h): (f32, f32, f32, f32)| x == 0.0 && h > 0.999;
    crate::views::toolbar_in_sidebar(s)
        && s.agent_banner().is_none()
        && is_webkit(s, key)
        && !s.awaits_page(key)
        && shown(s).is_some_and(|split| split.shares().into_iter().any(|(k, share)| k == key && full(share)))
}

/// The room between the panes and the window.
fn room(s: &State) -> f32 {
    margin(s).unwrap_or(size::INSET)
}

/// Where in the window the page that runs on under the sidebar begins: level with the panes beside
/// it, and no further out than the sidebar.
pub fn bed(s: &State) -> [f32; 2] {
    [room(s).min(size::INSET), room(s)]
}

/// The shown tab's split, once it has one.
pub fn shown(s: &State) -> Option<&Split<TabKey>> {
    s.splits.of(s.model.active?)
}

/// Follows where the page lies, for aiming a dragged tab at it and placing the start page's search.
fn track(area: El) -> El {
    area.on_layout(|s: &mut State, r: [f32; 4]| {
        s.bar.page = r;
        s.backdrop.page.set(r);
    })
}

/// The page area: the shown tab's page, or its split's panes, and where a dragged tab would join.
pub fn view(s: &State, p: &Palette) -> El {
    let mut area = track(col().key("page-area").grow(1.0).w_full().min_h(0.0));
    match shown(s) {
        Some(split) => area = panes(s, area, split, p),
        None => {
            if let Some(t) = s.active_tab() {
                area = match frame(s) {
                    Some(room) => area.fill(p.backdrop).padding(room).child(tab_page(s, t, p).radius(corner(s)).clip_rounded(corner(s))),
                    None => area.child(crate::dev::frame(s, tab_page(s, t, p), p)),
                };
            }
        }
    }
    if let Some(Target::Page(before)) = s.drag.filter(|d| d.lifted).and_then(|d| d.target) {
        area = area.child(
            el().key("split-drop")
                .absolute_frac(if before { 0.0 } else { 0.5 }, 0.0)
                .w_frac(0.5)
                .h_full()
                .padding(space::S4)
                .motion(motion::PANEL)
                .a11y_hidden()
                .child(
                    design::drop_target(el(), p).w_full().h_full().radius(radius::float()).center().child(
                        row()
                            .h(size::BUTTON)
                            .px(space::S5)
                            .radius(radius::CONTROL)
                            .center()
                            .fill(p.float)
                            .shadow(4.0, 14.0, p.lift)
                            .child(text(browser_core::split::side_label(before)).font(type_::LABEL).color(p.ink)),
                    ),
                ),
        );
    }
    area
}

fn panes(s: &State, mut area: El, split: &Split<TabKey>, p: &Palette) -> El {
    let spring = if s.resizing || s.prefs.reduce_motion { motion::INSTANT } else { motion::PANEL };
    let room = room(s);
    for (key, (x, y, w, h)) in split.shares() {
        let Some(t) = s.tab(key) else { continue };
        let on = s.model.active == Some(key);
        let flush = is_flush(s, key);
        // Half the gutter towards another pane, the window's inset elsewhere; the ring's room is part of both.
        let inset = |outer: bool| (if outer { room } else { GUTTER / 2.0 } - RING).max(0.0);
        let [left, right] = [x == 0.0, x + w > 0.999].map(inset);
        let [top, bottom] = [y == 0.0, y + h > 0.999].map(inset);
        let pane = if flush { flush_pane(s, t, on, p) } else { inset_pane(s, t, on, p) };
        area = area.child(
            col()
                .key(format!("pane-{}", key_id(key)))
                .absolute_frac(x, y)
                .w_frac(w)
                .h_frac(h)
                .motion(spring)
                .pl(if flush { 0.0 } else { left })
                .pr(if flush { GUTTER / 2.0 } else { right })
                .pt(if flush { room } else { top })
                .pb(if flush { room } else { bottom })
                .hover_group()
                .on_any_press(move |s: &mut State, _: PointerButton, e: PointerEvent, _: &mut Tx| {
                    // The gutter is the divider's, which only resizes.
                    let edge = GUTTER / 2.0;
                    if e.x > edge && e.y > edge && e.x < e.w - edge && e.y < e.h - edge {
                        s.focus_pane(key);
                    }
                })
                .child(pane)
                .children((!on).then(|| host_pill(s, t))),
        );
    }
    for (divider, (x, y, w, h)) in split.dividers() {
        let column = divider == Divider::Column;
        let line = el()
            .key(if column { "split-column" } else { "split-row" })
            .role("separator")
            .label(if column { "Resize columns" } else { "Resize rows" })
            .absolute_frac(x, y)
            .cursor(if column { Cursor::ResizeColumn } else { Cursor::ResizeRow })
            .motion(spring);
        let line = if column { line.w(GUTTER).h_frac(h).ml(-GUTTER / 2.0) } else { line.h(GUTTER).w_frac(w).mt(-GUTTER / 2.0) };
        area = area.child(line.hover_fill(p.press).on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let Some(active) = s.model.active else { return };
            s.resizing = d.phase != Phase::Up;
            let ([left, top, width, height], [px, py]) = (s.bar.page, d.window_point());
            if d.clicks == 2 && d.phase == Phase::Up {
                s.splits.equalise(active);
                return tx.animated();
            }
            if d.phase == Phase::Move {
                let share = if column { ratio_at(px - left, width) } else { ratio_at(py - top, height) };
                s.splits.resize(active, divider, share);
            }
            tx.instant();
        }));
    }
    area
}

/// A pane with the gutter all round. A page in the engine's own view covers what is drawn under it,
/// so the ring has room of its own, also while unlit.
fn inset_pane(s: &State, t: &Tab, on: bool, p: &Palette) -> El {
    let corner = corner(s);
    let pane = col().grow(1.0).min_h(0.0).padding(RING).child(pane_page(s, t, on, p).radius(corner).clip_rounded(corner));
    pane.children(on.then(|| ring(corner, p).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))))
}

fn pane_page(s: &State, t: &Tab, on: bool, p: &Palette) -> El {
    tab_page(s, t, p).children((!on).then(|| crate::safety::stopped_beside(s, t.key)).flatten())
}

fn ring(corner: f32, p: &Palette) -> El {
    el().key("pane-ring").radius(corner + RING).a11y_hidden().border(RING + LAP, p.accent)
}

/// The left pane, whose page runs on under the sidebar. Its ring fades out towards that.
fn flush_pane(s: &State, t: &Tab, on: bool, p: &Palette) -> El {
    let corner = corner(s);
    let [left, _] = bed(s);
    let bed = s.pages.get(&t.key).and_then(|pg| pg.slot()).map(|slot| {
        let beside = if left > 0.0 { radius::float() } else { 0.0 };
        crate::views::page_view(s, t.key, "pane-bed", |at| {
            at.pin(Some(left - s.sidebar_width - size::INSET), Some(0.0), Some(0.0), Some(0.0))
                .clip_corners([beside, corner, corner, beside])
                .native_view_under(slot)
        })
    });
    let ring = on.then(|| {
        let ring = ring(corner, p).pin(Some(-2.0 * corner - space::S7), Some(0.0), Some(0.0), Some(0.0));
        el().key("pane-ring-room").pin(Some(0.0), Some(-RING), Some(-RING), Some(-RING)).a11y_hidden().clip_fade_x_linear(space::S7, 0.0).child(ring)
    });
    col().grow(1.0).min_h(0.0).children(bed).child(pane_page(s, t, on, p)).children(ring)
}

/// Names the site of a pane not in use while the pointer is over it; the address field names the
/// one in use.
pub(crate) fn host_pill(s: &State, t: &Tab) -> El {
    let dark = s.drawn_dark.get();
    let glass = is_blurred(s, t.key);
    let pill = row().key("pane-host").h(31.0).px(space::S5 + space::S1).gap(space::S4).center_y();
    let place = shown(s).and_then(|split| split.shares().iter().position(|(key, _)| *key == t.key));
    let (pill, p) = s.address_shape(&format!("pane-host-{place:?}"), pill, if glass { t.connection } else { Connection::Unknown }, None, dark, radius::CONTROL);
    let (icon, ink, label) = connection_mark(t.connection, &p);
    let insecure = t.connection == Connection::NotSecure;
    let host = browser_core::command::history_detail(&t.url).0;
    let words = Palette { ink: if insecure { p.not_secure } else { p.ink }, ..p };
    let pill = pill.role("status").label(format!("{label} — {host}")).child(glyph(icon, size::ICON, ink)).child(host_text(&host, insecure, &words));
    row().pin(Some(0.0), Some(11.0), Some(0.0), None).center().group_opacity(0.0, 1.0).child(pill)
}

/// The toolbar's button while tabs are split: swap, rotate, or close the split.
pub fn toolbar_button(s: &State, p: &Palette) -> Option<El> {
    shown(s)?;
    let button = crate::views::button("split-menu", "columns-2", "Split View", p)
        .tip("Split View", tip::keys(s, crate::keys::Command::ToggleSplit))
        .size(size::BUTTON, size::BUTTON);
    Some(button.on_press(|s: &mut State, tx: &mut Tx| crate::tab_menus::split(s, tx)))
}
